use crate::config::AppConfig;
use crate::model::{
    Bridge, BridgeSource, BridgeStatus, TrafficStats, VpnPhase, VpnState, now_epoch_ms,
};
use crate::paths::{AppPaths, set_owner_only_file};
use crate::platform;
use crate::repository::BridgeRepository;
use crate::setup::EngineBinaries;
use crate::socks_probe;
use crate::tester;
use crate::tor::TorEngine;
use crate::tunnel::TunnelHandle;
use chrono::Local;
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

const MAX_LOG_LINES: usize = 350;
const MAX_LOG_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Clone)]
pub struct SharedStatus {
    state: Arc<Mutex<VpnState>>,
    logs: Arc<Mutex<VecDeque<String>>>,
    progress: Arc<AtomicU8>,
    log_file: std::path::PathBuf,
    echo_stdout: bool,
}

impl SharedStatus {
    pub fn new(paths: &AppPaths, mode: &str, echo_stdout: bool) -> Self {
        let mut st = VpnState::default();
        st.mode = mode.to_string();
        Self {
            state: Arc::new(Mutex::new(st)),
            logs: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES))),
            progress: Arc::new(AtomicU8::new(0)),
            log_file: paths.log_file.clone(),
            echo_stdout,
        }
    }

    pub fn snapshot_state(&self) -> VpnState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn snapshot_logs(&self, max_lines: Option<usize>) -> Vec<String> {
        let Ok(g) = self.logs.lock() else {
            return Vec::new();
        };
        let n = max_lines.unwrap_or(g.len()).min(g.len());
        g.iter().skip(g.len() - n).cloned().collect()
    }

    pub fn reset_progress(&self) {
        self.progress.store(0, Ordering::Relaxed);
        self.update_state(|s| s.progress_percent = 0);
    }

    pub fn advance_progress(&self, target: u8, cap: u8) {
        let clamped = target.clamp(1, cap);
        loop {
            let cur = self.progress.load(Ordering::Relaxed);
            if clamped <= cur {
                return;
            }
            if self
                .progress
                .compare_exchange(cur, clamped, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
            {
                self.update_state(|s| {
                    if s.phase.is_busy() {
                        s.progress_percent = clamped;
                    }
                });
                return;
            }
        }
    }

    pub fn update_state<F: FnOnce(&mut VpnState)>(&self, f: F) {
        if let Ok(mut g) = self.state.lock() {
            f(&mut g);
        }
    }

    pub fn append_log(&self, message: impl AsRef<str>) {
        let msg = message.as_ref();
        let pct = self.progress.load(Ordering::Relaxed);
        let is_connected = self
            .state
            .lock()
            .map(|s| s.phase == VpnPhase::Connected)
            .unwrap_or(false);

        let prefix = if pct >= 100 || is_connected {
            format!("[{}]", Local::now().format("%H:%M:%S"))
        } else {
            format!("[{:02}%]", pct.min(99))
        };
        let line = format!("{prefix} {msg}");

        if self.echo_stdout {
            println!("{line}");
        }

        if let Ok(mut g) = self.logs.lock() {
            if g.len() >= MAX_LOG_LINES {
                g.pop_front();
            }
            g.push_back(line.clone());
        }

        if let Ok(meta) = fs::metadata(&self.log_file)
            && meta.len() > MAX_LOG_FILE_BYTES
        {
            let _ = fs::write(&self.log_file, "");
        }
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_file)
        {
            let _ = writeln!(f, "{line}");
            set_owner_only_file(&self.log_file);
        }
    }
}

pub async fn run_session(
    paths: AppPaths,
    cfg: AppConfig,
    bins: EngineBinaries,
    socks_only: bool,
    force_refresh: bool,
    status: SharedStatus,
    shutdown: CancellationToken,
) {
    let repo = match BridgeRepository::new(paths.clone()) {
        Ok(r) => r,
        Err(e) => {
            status.append_log(format!("ERROR: failed to initialize HTTP client: {e}"));
            status.update_state(|s| {
                s.phase = VpnPhase::Error;
                s.error_message = Some(e.to_string());
            });
            return;
        }
    };

    let mut tor = TorEngine::new(paths.clone(), bins, cfg.socks_port);
    let mut active_tunnel: Option<TunnelHandle> = None;

    status.reset_progress();
    status.update_state(|s| {
        s.phase = VpnPhase::FetchingBridges;
        s.error_message = None;
    });
    status.advance_progress(3, 95);
    status.append_log(format!(
        "Netanet v{} ({}/{})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    status.append_log(format!(
        "Initializing {} pipeline",
        if socks_only { "SOCKS5" } else { "system TUN" }
    ));

    // Monotonic progress heartbeat matching Android VpnOrchestrator
    let heartbeat_status = status.clone();
    let heartbeat_stop = CancellationToken::new();
    let hb_stop_clone = heartbeat_stop.clone();
    let hb_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = hb_stop_clone.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_millis(2400)) => {
                    let st = heartbeat_status.snapshot_state();
                    if st.phase.is_busy() && st.progress_percent >= 1 && st.progress_percent < 93 {
                        heartbeat_status.advance_progress(st.progress_percent + 1, 94);
                    }
                }
            }
        }
    });

    // Outer loop enables automatic reconnect failover if a bridge dies after connecting
    let mut cycle: u32 = 0;
    'outer: while !shutdown.is_cancelled() {
        cycle += 1;
        if let Some(tun) = active_tunnel.take() {
            tun.stop().await;
        }

        let mut bridges = if force_refresh || cycle > 1 || cfg.auto_refresh_on_connect {
            let loaded = repo
                .fetch_latest(&cfg, |m| status.append_log(m))
                .await;
            for w in &loaded.warnings {
                status.append_log(format!("WARN: {w}"));
            }
            status.update_state(|s| s.lists_meta = loaded.meta.clone());
            loaded.bridges
        } else {
            let cached = repo.load_cached();
            if cached.bridges.is_empty() {
                let loaded = repo
                    .fetch_latest(&cfg, |m| status.append_log(m))
                    .await;
                for w in &loaded.warnings {
                    status.append_log(format!("WARN: {w}"));
                }
                status.update_state(|s| s.lists_meta = loaded.meta.clone());
                loaded.bridges
            } else {
                status.update_state(|s| s.lists_meta = cached.meta.clone());
                cached.bridges
            }
        };

        if bridges.is_empty() {
            status.append_log("Bridge lists empty, retrying in 3s...");
            tokio::select! {
                _ = shutdown.cancelled() => break 'outer,
                _ = tokio::time::sleep(Duration::from_secs(3)) => continue 'outer,
            }
        }

        status.advance_progress(8, 95);
        let tor_timeout = (cfg.tor_attempt_timeout_sec + (cycle.saturating_sub(1) as u64) * 10).min(65);
        let probe_timeout = (cfg.probe_timeout_ms + (cycle.saturating_sub(1) as u64) * 800).min(6000);

        let webtunnels: Vec<Bridge> = bridges
            .iter()
            .filter(|b| b.source == BridgeSource::WebTunnelList)
            .cloned()
            .collect();
        let top100: Vec<Bridge> = bridges
            .iter()
            .filter(|b| b.source == BridgeSource::Top100List)
            .cloned()
            .collect();
        let backup_wt: Vec<Bridge> = bridges
            .drain(..)
            .filter(|b| b.source == BridgeSource::WebTunnelBackup)
            .collect();

        // Stage 1/3: Primary WebTunnel (all tested first)
        if !webtunnels.is_empty() && !shutdown.is_cancelled() {
            status.append_log(format!("Stage 1/3: Probing primary WebTunnel ({})", webtunnels.len()));
            let candidates = probe_phase(
                &status,
                VpnPhase::TestingWebTunnel,
                &webtunnels,
                probe_timeout,
                6,
                10,
                22,
                &shutdown,
            )
            .await;

            if !candidates.is_empty() {
                status.append_log(format!(
                    "Primary WebTunnel reachable: {}/{}",
                    candidates.len(),
                    webtunnels.len()
                ));
                let step = (38 - 22) / candidates.len().max(1);
                for (i, cand) in candidates.iter().enumerate() {
                    if shutdown.is_cancelled() {
                        break 'outer;
                    }
                    status.advance_progress((22 + i * step).min(94) as u8, 94);
                    if let Some((tun, stats_rx)) = try_establish(
                        &paths,
                        &cfg,
                        &mut tor,
                        cand,
                        tor_timeout,
                        socks_only,
                        &status,
                        &shutdown,
                    )
                    .await
                    {
                        heartbeat_stop.cancel();
                        active_tunnel = tun;
                        let keep_going = monitor_connected(
                            cand,
                            tor.active_socks_port().unwrap_or(cfg.socks_port),
                            &mut active_tunnel,
                            stats_rx,
                            &status,
                            &shutdown,
                        )
                        .await;
                        if !keep_going {
                            break 'outer;
                        }
                        status.append_log("Connection lost, starting failover reconnect...");
                        continue 'outer;
                    }
                    let cur = status.snapshot_state().progress_percent;
                    status.advance_progress(cur.saturating_add(2), 94);
                }
                status.append_log("Primary WebTunnel exhausted, falling back to Top 100");
            } else {
                status.append_log("No primary WebTunnel reachable, falling back to Top 100");
                status.advance_progress(24, 94);
            }
        }

        // Stage 2/3: Top 100
        if !top100.is_empty() && !shutdown.is_cancelled() {
            status.append_log(format!("Stage 2/3: Probing Top 100 ({})", top100.len()));
            let candidates = probe_phase(
                &status,
                VpnPhase::TestingTop100,
                &top100,
                probe_timeout,
                10,
                38,
                52,
                &shutdown,
            )
            .await;

            let pool = if !candidates.is_empty() {
                candidates
            } else {
                top100.iter().take(10).cloned().collect()
            };
            status.append_log(format!("Top 100 candidates ready: {}", pool.len()));
            let step = (72 - 52) / pool.len().max(1);
            for (i, cand) in pool.iter().enumerate() {
                if shutdown.is_cancelled() {
                    break 'outer;
                }
                status.advance_progress((52 + i * step.max(1)).min(94) as u8, 94);
                if let Some((tun, stats_rx)) = try_establish(
                    &paths,
                    &cfg,
                    &mut tor,
                    cand,
                    tor_timeout,
                    socks_only,
                    &status,
                    &shutdown,
                )
                .await
                {
                    heartbeat_stop.cancel();
                    active_tunnel = tun;
                    let keep_going = monitor_connected(
                        cand,
                        tor.active_socks_port().unwrap_or(cfg.socks_port),
                        &mut active_tunnel,
                        stats_rx,
                        &status,
                        &shutdown,
                    )
                    .await;
                    if !keep_going {
                        break 'outer;
                    }
                    status.append_log("Connection lost, starting failover reconnect...");
                    continue 'outer;
                }
                let cur = status.snapshot_state().progress_percent;
                status.advance_progress(cur.saturating_add(1), 94);
            }
        }

        // Stage 3/3: Backup WebTunnel collector
        if !backup_wt.is_empty() && !shutdown.is_cancelled() {
            status.append_log(format!(
                "Stage 3/3: Probing backup WebTunnel mirror ({})",
                backup_wt.len()
            ));
            let candidates = probe_phase(
                &status,
                VpnPhase::TestingWebTunnel,
                &backup_wt,
                probe_timeout,
                10,
                72,
                82,
                &shutdown,
            )
            .await;

            if !candidates.is_empty() {
                status.append_log(format!(
                    "Backup WebTunnel reachable: {}/{}",
                    candidates.len(),
                    backup_wt.len()
                ));
                let limited: Vec<Bridge> = candidates.into_iter().take(20).collect();
                let step = (93 - 82) / limited.len().max(1);
                for (i, cand) in limited.iter().enumerate() {
                    if shutdown.is_cancelled() {
                        break 'outer;
                    }
                    status.advance_progress((82 + i * step.max(1)).min(94) as u8, 94);
                    if let Some((tun, stats_rx)) = try_establish(
                        &paths,
                        &cfg,
                        &mut tor,
                        cand,
                        tor_timeout,
                        socks_only,
                        &status,
                        &shutdown,
                    )
                    .await
                    {
                        heartbeat_stop.cancel();
                        active_tunnel = tun;
                        let keep_going = monitor_connected(
                            cand,
                            tor.active_socks_port().unwrap_or(cfg.socks_port),
                            &mut active_tunnel,
                            stats_rx,
                            &status,
                            &shutdown,
                        )
                        .await;
                        if !keep_going {
                            break 'outer;
                        }
                        status.append_log("Connection lost, starting failover reconnect...");
                        continue 'outer;
                    }
                    let cur = status.snapshot_state().progress_percent;
                    status.advance_progress(cur.saturating_add(1), 94);
                }
            } else {
                status.append_log("No backup WebTunnel bridges reachable");
            }
        }

        if cycle >= 4 {
            status.append_log("ERROR: Unable to establish connection after 4 retry cycles");
            status.update_state(|s| {
                s.phase = VpnPhase::Error;
                s.progress_percent = 0;
                s.error_message = Some("Unable to establish connection".to_string());
            });
            break 'outer;
        }
        status.append_log(format!("Starting retry cycle #{} in 2s...", cycle + 1));
        tokio::select! {
            _ = shutdown.cancelled() => break 'outer,
            _ = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }

    heartbeat_stop.cancel();
    hb_task.abort();

    status.update_state(|s| s.phase = VpnPhase::Stopping);
    status.append_log("Closing tunnel...");
    if let Some(tun) = active_tunnel.take() {
        tun.stop().await;
    }
    tor.stop().await;
    status.reset_progress();
    status.update_state(|s| {
        s.phase = VpnPhase::Disconnected;
        s.active_bridge = None;
        s.testing_endpoint = None;
        s.socks_port = None;
        s.exit_ip = None;
        s.connected_since_epoch_ms = None;
        s.traffic = TrafficStats::default();
    });
    status.append_log("Session ended");
}

#[allow(clippy::too_many_arguments)]
async fn probe_phase(
    status: &SharedStatus,
    phase: VpnPhase,
    list: &[Bridge],
    timeout_ms: u64,
    concurrency: usize,
    start_pct: usize,
    end_pct: usize,
    shutdown: &CancellationToken,
) -> Vec<Bridge> {
    status.update_state(|s| s.phase = phase);
    let total = list.len().max(1);
    let mut done = 0usize;

    let results = tokio::select! {
        _ = shutdown.cancelled() => return Vec::new(),
        r = tester::probe_all(list, timeout_ms, concurrency, |b, res| {
            done += 1;
            let pct = start_pct + ((end_pct - start_pct) * done / total);
            status.advance_progress(pct as u8, 94);
            if res.reachable {
                status.append_log(format!(
                    "OK [{} {}/{}] {} {}ms",
                    b.source.tag(),
                    done,
                    list.len(),
                    b.display_endpoint(),
                    res.latency_ms.unwrap_or(0)
                ));
            } else {
                status.append_log(format!(
                    "FAIL [{} {}/{}] {} ({})",
                    b.source.tag(),
                    done,
                    list.len(),
                    b.display_endpoint(),
                    res.error.as_deref().unwrap_or("unreachable")
                ));
            }
        }) => r,
    };

    let map: std::collections::HashMap<_, _> =
        results.into_iter().map(|r| (r.bridge_id.clone(), r)).collect();

    let mut reachable: Vec<Bridge> = list
        .iter()
        .filter_map(|b| {
            let r = map.get(&b.id)?;
            if r.reachable {
                let mut copy = b.clone();
                copy.latency_ms = r.latency_ms;
                copy.status = BridgeStatus::Reachable;
                Some(copy)
            } else {
                None
            }
        })
        .collect();
    reachable.sort_by_key(|b| b.latency_ms.unwrap_or(u64::MAX));
    reachable
}

#[allow(clippy::too_many_arguments)]
async fn try_establish(
    paths: &AppPaths,
    cfg: &AppConfig,
    tor: &mut TorEngine,
    bridge: &Bridge,
    timeout_sec: u64,
    socks_only: bool,
    status: &SharedStatus,
    shutdown: &CancellationToken,
) -> Option<(Option<TunnelHandle>, watch::Receiver<TrafficStats>)> {
    status.update_state(|s| {
        s.phase = VpnPhase::StartingTor;
        s.testing_endpoint = Some(bridge.display_endpoint());
    });

    // Resolve bypass IPs before TUN routing goes up
    let bypass_ips = if socks_only {
        Vec::new()
    } else {
        platform::resolve_bridge_bypass_ips(bridge).await
    };

    let status_log = status.clone();
    let status_prog = status.clone();
    let outcome = tokio::select! {
        _ = shutdown.cancelled() => return None,
        o = tor.try_connect_with_bridge(
            bridge,
            timeout_sec,
            move |m| status_log.append_log(m),
            move |pct, summary| {
                let cur = status_prog.snapshot_state().progress_percent;
                let base = cur.max(28) as f32;
                let mapped = (base + ((94.0 - base) * (pct as f32 / 100.0) * 0.45)) as u8;
                status_prog.advance_progress(mapped.max(cur + u8::from(pct >= 25 && cur < 92)), 94);
                status_prog.update_state(|s| s.tor_bootstrap_percent = pct);
                if !summary.is_empty() && pct > 0 {
                    status_prog.append_log(format!("Tor bootstrap {pct}%: {summary}"));
                }
            },
        ) => o,
    }?;

    status.advance_progress(96, 99);
    let (stats_tx, stats_rx) = watch::channel(TrafficStats::default());

    let tunnel_handle = if socks_only {
        status.append_log(format!(
            "SOCKS5 mode active on 127.0.0.1:{} (no system TUN)",
            outcome.socks_port
        ));
        None
    } else {
        status.update_state(|s| s.phase = VpnPhase::EstablishingTunnel);
        status.append_log(format!(
            "Starting system TUN (dns={:?}, bypass={} IPs)...",
            cfg.dns_mode,
            bypass_ips.len()
        ));
        let st_cb = status.clone();
        let cb: Arc<Mutex<Box<dyn FnMut(String) + Send>>> =
            Arc::new(Mutex::new(Box::new(move |m: String| st_cb.append_log(m))));
        match TunnelHandle::start(
            paths.clone(),
            outcome.socks_port,
            bypass_ips,
            cfg.bypass_cidrs.clone(),
            cfg.ipv6_enabled,
            cfg.dns_mode,
            stats_tx,
            cb,
        )
        .await
        {
            Ok(h) => {
                status.append_log(format!(
                    "System TUN up (virtual DNS 198.18.0.0/15, socks5=127.0.0.1:{})",
                    outcome.socks_port
                ));
                Some(h)
            }
            Err(e) => {
                status.append_log(format!("ERROR: {e}"));
                status.append_log(platform::elevation_hint());
                return None;
            }
        }
    };

    status.advance_progress(99, 99);
    status.progress.store(100, Ordering::Relaxed);
    let mut active = bridge.clone();
    active.status = BridgeStatus::Active;
    active.latency_ms = outcome.check_latency_ms.or(bridge.latency_ms);

    status.update_state(|s| {
        s.phase = VpnPhase::Connected;
        s.progress_percent = 100;
        s.tor_bootstrap_percent = 100;
        s.active_bridge = Some(active);
        s.testing_endpoint = None;
        s.socks_port = Some(outcome.socks_port);
        s.exit_ip = outcome.exit_ip.clone();
        s.connected_since_epoch_ms = Some(now_epoch_ms());
        s.error_message = None;
    });
    status.append_log("Connected successfully");
    Some((tunnel_handle, stats_rx))
}

async fn monitor_connected(
    _bridge: &Bridge,
    socks_port: u16,
    tunnel: &mut Option<TunnelHandle>,
    stats_rx: watch::Receiver<TrafficStats>,
    status: &SharedStatus,
    shutdown: &CancellationToken,
) -> bool {
    let mut tick: u64 = 0;
    let mut consecutive_failures: u32 = 0;

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => return false,
            _ = tokio::time::sleep(Duration::from_secs(5)) => {
                tick += 1;
                if let Some(tun) = tunnel.as_ref()
                    && tun.is_finished()
                {
                    status.append_log("WARN: System TUN stopped unexpectedly");
                    return true;
                }

                let tr = stats_rx.borrow().clone();
                status.update_state(|s| s.traffic = tr.clone());
                let st = status.snapshot_state();
                let up_sec = st
                    .connected_since_epoch_ms
                    .map(|ms| now_epoch_ms().saturating_sub(ms) / 1000)
                    .unwrap_or(0);
                let mm = up_sec / 60;
                let ss = up_sec % 60;

                if tick.is_multiple_of(6) {
                    let check = socks_probe::verify(socks_port, 10_000).await;
                    if check.ok {
                        consecutive_failures = 0;
                        let ip = check
                            .exit_ip
                            .clone()
                            .or(st.exit_ip)
                            .unwrap_or_else(|| "ok".to_string());
                        if let Some(new_ip) = check.exit_ip {
                            status.update_state(|s| s.exit_ip = Some(new_ip));
                        }
                        status.append_log(format!(
                            "Keepalive OK · exit={ip} · rtt={}ms",
                            check.latency_ms.unwrap_or(0)
                        ));
                    } else {
                        consecutive_failures += 1;
                        status.append_log(format!(
                            "WARN: Keepalive failed ({consecutive_failures}/2): {}",
                            check.error.unwrap_or_else(|| "unknown".to_string())
                        ));
                        if consecutive_failures >= 2 {
                            return true;
                        }
                    }
                } else {
                    let rx_kb = tr.rx_speed_bps as f64 / 1024.0;
                    let tx_kb = tr.tx_speed_bps as f64 / 1024.0;
                    let total_mb = (tr.rx_bytes + tr.tx_bytes) as f64 / (1024.0 * 1024.0);
                    status.append_log(format!(
                        "uptime {mm:02}:{ss:02} · rx {rx_kb:.1} KB/s · tx {tx_kb:.1} KB/s · total {total_mb:.2} MB"
                    ));
                }
            }
        }
    }
}
