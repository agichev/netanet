use crate::config::DnsMode;
use crate::model::TrafficStats;
use crate::paths::{AppPaths, write_private_file};
use anyhow::{Context, Result, bail};
use std::ffi::c_void;
use std::net::IpAddr;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tproxy_config::IpCidr;
use tun2proxy::{ArgDns, Args, TrafficStatus, tun2proxy_set_traffic_status_callback};

static LAST_RX: AtomicU64 = AtomicU64::new(0);
static LAST_TX: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" fn traffic_cb(status: *const TrafficStatus, _ctx: *mut c_void) {
    if !status.is_null() {
        let st = unsafe { *status };
        LAST_RX.store(st.rx, Ordering::Relaxed);
        LAST_TX.store(st.tx, Ordering::Relaxed);
    }
}

pub struct TunnelHandle {
    shutdown: CancellationToken,
    task: JoinHandle<std::io::Result<usize>>,
    stats_task: JoinHandle<()>,
    paths: AppPaths,
}

impl TunnelHandle {
    pub async fn start(
        paths: AppPaths,
        socks_port: u16,
        bypass_ips: Vec<IpAddr>,
        user_bypass_cidrs: Vec<String>,
        ipv6_enabled: bool,
        dns_mode: DnsMode,
        stats_tx: watch::Sender<TrafficStats>,
        on_log: Arc<Mutex<Box<dyn FnMut(String) + Send>>>,
    ) -> Result<Self> {
        if socks_port == 0 {
            bail!("Invalid SOCKS5 port 0");
        }

        LAST_RX.store(0, Ordering::Relaxed);
        LAST_TX.store(0, Ordering::Relaxed);
        unsafe {
            tun2proxy_set_traffic_status_callback(1, Some(traffic_cb), std::ptr::null_mut());
        }

        let proxy_url = format!("socks5://127.0.0.1:{socks_port}");
        let proxy = socks5_impl::ProxyParameters::try_from(proxy_url.as_str())
            .map_err(|e| anyhow::anyhow!("Invalid proxy URL: {e}"))?;

        let mut args = Args::default();
        args.proxy = proxy;
        args.setup = true;
        args.ipv6_enabled = ipv6_enabled;
        args.mtu = 1500;
        args.exit_on_fatal_error = false;
        args.dns = match dns_mode {
            DnsMode::Virtual => ArgDns::Virtual,
            DnsMode::OverTcp => ArgDns::OverTcp,
        };
        // Non-routable RFC2544 address inside Virtual DNS pool -> fails closed on teardown race
        args.dns_addr = IpAddr::from_str("198.18.0.1")?;
        args.virtual_dns_pool = IpCidr::from_str("198.18.0.0/15")
            .map_err(|e| anyhow::anyhow!("Invalid virtual DNS pool: {e}"))?;

        #[cfg(target_os = "linux")]
        {
            args.tun = Some("netanet0".to_string());
        }
        #[cfg(target_os = "windows")]
        {
            args.tun = Some("Netanet".to_string());
        }

        for ip in bypass_ips {
            let prefix = if ip.is_ipv4() { 32 } else { 128 };
            let cidr_str = format!("{ip}/{prefix}");
            if let Ok(cidr) = IpCidr::from_str(&cidr_str)
                && !args.bypass.contains(&cidr)
            {
                args.bypass.push(cidr);
            }
        }
        for raw in &user_bypass_cidrs {
            let trimmed = raw.trim();
            let cidr_opt = if let Ok(c) = IpCidr::from_str(trimmed) {
                Some(c)
            } else if let Ok(ip) = trimmed.parse::<IpAddr>() {
                let prefix = if ip.is_ipv4() { 32 } else { 128 };
                IpCidr::from_str(&format!("{ip}/{prefix}")).ok()
            } else {
                None
            };
            if let Some(c) = cidr_opt
                && !args.bypass.contains(&c)
            {
                args.bypass.push(c);
            }
        }

        // Write crash marker so `netanet recover` knows if process died without restoring routes
        let lock_body = serde_json::json!({
            "pid": std::process::id(),
            "tun": args.tun.clone().unwrap_or_default(),
            "socks_port": socks_port,
        });
        let _ = write_private_file(&paths.tun_lock_file, lock_body.to_string().as_bytes());

        let shutdown = CancellationToken::new();
        let shutdown_clone = shutdown.clone();
        let lock_file_for_task = paths.tun_lock_file.clone();
        let on_log_task = Arc::clone(&on_log);

        let task = tokio::spawn(async move {
            let res = tun2proxy::general_run_async(args, 1500, false, shutdown_clone).await;
            let _ = std::fs::remove_file(&lock_file_for_task);
            if let Err(ref e) = res
                && let Ok(mut cb) = on_log_task.lock()
            {
                cb(format!("TUN error: {e}"));
            }
            res
        });

        // Give TUN driver a brief moment to initialize or report an immediate permission error
        tokio::time::sleep(std::time::Duration::from_millis(650)).await;
        if task.is_finished() {
            let res = task
                .await
                .context("TUN task panicked")?
                .context("Failed to start system TUN")?;
            let _ = std::fs::remove_file(&paths.tun_lock_file);
            bail!("TUN exited immediately after {res} sessions");
        }

        let stats_shutdown = shutdown.clone();
        let stats_task = tokio::spawn(async move {
            let mut prev_rx = 0u64;
            let mut prev_tx = 0u64;
            let mut prev_time = Instant::now();
            loop {
                tokio::select! {
                    _ = stats_shutdown.cancelled() => break,
                    _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {
                        let rx = LAST_RX.load(Ordering::Relaxed);
                        let tx = LAST_TX.load(Ordering::Relaxed);
                        let now = Instant::now();
                        let dt = now.duration_since(prev_time).as_secs_f64().max(0.25);
                        let rx_speed = (rx.saturating_sub(prev_rx) as f64 / dt) as u64;
                        let tx_speed = (tx.saturating_sub(prev_tx) as f64 / dt) as u64;
                        prev_rx = rx;
                        prev_tx = tx;
                        prev_time = now;
                        let _ = stats_tx.send(TrafficStats {
                            rx_bytes: rx,
                            tx_bytes: tx,
                            rx_speed_bps: rx_speed,
                            tx_speed_bps: tx_speed,
                        });
                    }
                }
            }
        });

        Ok(Self {
            shutdown,
            task,
            stats_task,
            paths,
        })
    }

    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    pub async fn stop(self) {
        self.shutdown.cancel();
        self.stats_task.abort();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), self.task).await;
        let _ = std::fs::remove_file(&self.paths.tun_lock_file);
    }
}
