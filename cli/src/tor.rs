use crate::model::Bridge;
use crate::paths::{AppPaths, set_owner_only_file, write_private_file};
use crate::setup::EngineBinaries;
use crate::socks_probe;
use anyhow::{Context, Result, bail};
use regex::Regex;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};

static BOOTSTRAP_PROGRESS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"PROGRESS=(\d+)").unwrap());
static BOOTSTRAP_PCT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Bootstrapped\s+(\d+)%").unwrap());
static BOOTSTRAP_SUMMARY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"SUMMARY="([^"]+)""#).unwrap());
static LISTENER_PORT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r":(\d+)").unwrap());

#[derive(Debug, Clone)]
pub struct TorConnectOutcome {
    pub socks_port: u16,
    pub exit_ip: Option<String>,
    pub check_latency_ms: Option<u64>,
}

pub struct TorEngine {
    paths: AppPaths,
    bins: EngineBinaries,
    preferred_socks_port: u16,
    child: Option<Child>,
    control: Option<ControlClient>,
    active_socks_port: Option<u16>,
}

struct ControlClient {
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: tokio::net::tcp::OwnedWriteHalf,
}

impl ControlClient {
    async fn connect_and_auth(control_port: u16, cookie_path: &Path) -> Result<Self> {
        let stream = TcpStream::connect(("127.0.0.1", control_port))
            .await
            .with_context(|| format!("Failed to connect to Tor ControlPort 127.0.0.1:{control_port}"))?;
        let (read_half, write_half) = stream.into_split();
        let mut client = Self {
            reader: BufReader::new(read_half),
            writer: write_half,
        };

        let cookie = fs::read(cookie_path)
            .with_context(|| format!("Failed to read Tor cookie {}", cookie_path.display()))?;
        let cookie_hex = hex::encode(cookie);
        let auth_lines = client.cmd(&format!("AUTHENTICATE {cookie_hex}")).await?;
        if !auth_lines.iter().any(|l| l.starts_with("250")) {
            bail!("Tor control authentication rejected: {:?}", auth_lines);
        }
        Ok(client)
    }

    async fn cmd(&mut self, line: &str) -> Result<Vec<String>> {
        self.writer
            .write_all(format!("{line}\r\n").as_bytes())
            .await?;
        self.writer.flush().await?;

        let mut out = Vec::new();
        loop {
            let mut buf = String::new();
            let n = tokio::time::timeout(Duration::from_secs(10), self.reader.read_line(&mut buf))
                .await
                .context("Tor control command timeout")??;
            if n == 0 {
                bail!("Tor control connection closed");
            }
            let trimmed = buf.trim_end_matches(&['\r', '\n'][..]).to_string();
            // Skip asynchronous 650 events while reading synchronous reply
            if trimmed.starts_with("650 ") || trimmed.starts_with("650-") || trimmed.starts_with("650+") {
                continue;
            }
            let is_final = trimmed.len() >= 4
                && trimmed.as_bytes()[0..3].iter().all(|b| b.is_ascii_digit())
                && trimmed.as_bytes()[3] == b' ';
            out.push(trimmed);
            if is_final {
                break;
            }
        }
        Ok(out)
    }

    async fn get_info(&mut self, key: &str) -> Result<String> {
        let lines = self.cmd(&format!("GETINFO {key}")).await?;
        for l in &lines {
            if let Some(rest) = l.strip_prefix(&format!("250-{key}=")) {
                return Ok(rest.to_string());
            }
            if let Some(rest) = l.strip_prefix(&format!("250 {key}=")) {
                return Ok(rest.to_string());
            }
        }
        if let Some(err) = lines.iter().find(|l| !l.starts_with("250")) {
            bail!("GETINFO {key} failed: {err}");
        }
        Ok(String::new())
    }

    async fn set_conf(&mut self, args: &str) -> Result<()> {
        let lines = self.cmd(&format!("SETCONF {args}")).await?;
        if let Some(err) = lines.iter().find(|l| !l.starts_with("250")) {
            bail!("SETCONF failed: {err}");
        }
        Ok(())
    }

    async fn reset_conf(&mut self, key: &str) -> Result<()> {
        let _ = self.cmd(&format!("RESETCONF {key}")).await?;
        Ok(())
    }

    async fn signal(&mut self, sig: &str) -> Result<()> {
        let _ = self.cmd(&format!("SIGNAL {sig}")).await?;
        Ok(())
    }
}

impl TorEngine {
    pub fn new(paths: AppPaths, bins: EngineBinaries, preferred_socks_port: u16) -> Self {
        Self {
            paths,
            bins,
            preferred_socks_port,
            child: None,
            control: None,
            active_socks_port: None,
        }
    }

    pub fn active_socks_port(&self) -> Option<u16> {
        self.active_socks_port
    }

    fn format_tor_path(&self, p: &Path) -> String {
        // Compute a pure-ASCII relative path from tor_data_dir when possible (crucial on Windows
        // with non-ASCII usernames like Cyrillic, because Tor's C fopen uses the ANSI codepage).
        if let Some(rel) = relative_path(&self.paths.tor_data_dir, p) {
            return rel.to_string_lossy().to_string();
        }
        p.to_string_lossy().to_string()
    }

    fn quote_tor_arg(raw: &str) -> String {
        let escaped = raw.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }

    fn write_torrc(&self, bridge: &Bridge) -> Result<()> {
        let mut lines = Vec::new();
        lines.push("AvoidDiskWrites 1".to_string());
        lines.push("ClientOnly 1".to_string());
        lines.push("SafeLogging 1".to_string());
        lines.push("DataDirectory .".to_string());
        lines.push(format!(
            "SocksPort 127.0.0.1:{}",
            self.preferred_socks_port
        ));
        lines.push("SocksPolicy accept 127.0.0.1".to_string());
        lines.push("SocksPolicy reject *".to_string());
        lines.push("ControlPort auto".to_string());
        lines.push("ControlPortWriteToFile control_port".to_string());
        lines.push("CookieAuthentication 1".to_string());
        lines.push("CookieAuthFile control_auth_cookie".to_string());
        lines.push("AutomapHostsOnResolve 1".to_string());
        lines.push("VirtualAddrNetworkIPv4 10.192.0.0/10".to_string());
        lines.push("CircuitBuildTimeout 20".to_string());
        lines.push("LearnCircuitBuildTimeout 0".to_string());
        lines.push("KeepalivePeriod 60".to_string());
        lines.push("ConnectionPadding 0".to_string());
        lines.push("Log notice stdout".to_string());

        if let Some(ref g4) = self.bins.geoip {
            lines.push(format!("GeoIPFile {}", Self::quote_tor_arg(&self.format_tor_path(g4))));
        }
        if let Some(ref g6) = self.bins.geoip6 {
            lines.push(format!("GeoIPv6File {}", Self::quote_tor_arg(&self.format_tor_path(g6))));
        }

        if let Some(ref pt) = self.bins.pt_exe {
            let pt_str = self.format_tor_path(pt);
            let pt_arg = if pt_str.contains(' ') {
                Self::quote_tor_arg(&pt_str)
            } else {
                pt_str
            };
            let transports = if pt
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_lowercase().contains("obfs4proxy"))
            {
                "obfs4,meek_lite,scramblesuit"
            } else {
                "webtunnel,obfs4,meek_lite"
            };
            lines.push(format!("ClientTransportPlugin {transports} exec {pt_arg}"));
        }

        lines.push("UseBridges 1".to_string());
        lines.push(format!("Bridge {}", bridge.raw_line));

        let body = lines.join("\n") + "\n";
        write_private_file(&self.paths.torrc_file(), body.as_bytes())
    }

    async fn ensure_started<F>(&mut self, bridge: &Bridge, on_log: &mut F) -> Result<()>
    where
        F: FnMut(String),
    {
        // Check if existing child is still alive and control channel works
        if let Some(ref mut child) = self.child
            && matches!(child.try_wait(), Ok(None))
            && self.control.is_some()
        {
            return self.switch_bridge_live(bridge, on_log).await;
        }

        self.stop().await;
        self.write_torrc(bridge)?;
        let _ = fs::remove_file(self.paths.control_port_file());

        on_log(format!(
            "Starting Tor for {} {}",
            bridge.bridge_type.label().to_lowercase(),
            bridge.display_endpoint()
        ));

        let mut cmd = Command::new(&self.bins.tor_exe);
        cmd.arg("-f")
            .arg("torrc")
            .current_dir(&self.paths.tor_data_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .kill_on_drop(true);

        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        #[cfg(target_os = "linux")]
        if let Some(tor_dir) = self.bins.tor_exe.parent() {
            let mut ld = tor_dir.to_string_lossy().to_string();
            if let Ok(existing) = std::env::var("LD_LIBRARY_PATH")
                && !existing.is_empty()
            {
                ld = format!("{ld}:{existing}");
            }
            cmd.env("LD_LIBRARY_PATH", ld);
        }

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to launch {}", self.bins.tor_exe.display()))?;

        // Drain stdout in background so the pipe never stalls Tor, keeping last few lines for errors
        let recent_stdout: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>> =
            std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::with_capacity(12)));
        let recent_clone = std::sync::Arc::clone(&recent_stdout);
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                while let Ok(n) = reader.read_line(&mut line).await {
                    if n == 0 {
                        break;
                    }
                    let trimmed = line.trim().to_string();
                    if !trimmed.is_empty()
                        && let Ok(mut g) = recent_clone.lock()
                    {
                        if g.len() >= 12 {
                            g.pop_front();
                        }
                        g.push_back(trimmed);
                    }
                    line.clear();
                }
            });
        }

        self.child = Some(child);

        let port_file = self.paths.control_port_file();
        let cookie_file = self.paths.control_cookie_file();
        let deadline = Instant::now() + Duration::from_secs(20);
        let control_port = loop {
            if let Some(ref mut c) = self.child
                && let Ok(Some(status)) = c.try_wait()
            {
                tokio::time::sleep(Duration::from_millis(80)).await;
                let tail = recent_stdout
                    .lock()
                    .ok()
                    .and_then(|g| {
                        g.iter()
                            .rev()
                            .find(|l| l.contains("[err]") || l.contains("[warn]"))
                            .cloned()
                    })
                    .unwrap_or_default();
                if tail.is_empty() {
                    bail!("Tor exited prematurely with status {status}");
                } else {
                    bail!("Tor exited ({status}): {tail}");
                }
            }
            if let Ok(content) = fs::read_to_string(&port_file)
                && let Some(m) = LISTENER_PORT_RE.captures_iter(&content).last()
                && let Ok(p) = m[1].parse::<u16>()
                && p > 0
                && cookie_file.is_file()
            {
                set_owner_only_file(&port_file);
                set_owner_only_file(&cookie_file);
                break p;
            }
            if Instant::now() >= deadline {
                self.stop().await;
                bail!("Timed out waiting for Tor ControlPort");
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };

        let control = ControlClient::connect_and_auth(control_port, &cookie_file).await?;
        self.control = Some(control);
        on_log("Tor control channel authenticated".to_string());
        Ok(())
    }

    async fn switch_bridge_live<F>(&mut self, bridge: &Bridge, on_log: &mut F) -> Result<()>
    where
        F: FnMut(String),
    {
        let ctrl = self
            .control
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Tor control unavailable"))?;
        ctrl.set_conf("DisableNetwork=1").await?;
        ctrl.reset_conf("Bridge").await?;
        // Double-quoted Bridge value is safe because parser rejects ", ', \, ;, \r, \n, \0
        ctrl.set_conf(&format!("UseBridges=1 Bridge=\"{}\"", bridge.raw_line))
            .await?;
        let _ = ctrl.cmd("DROPGUARDS").await;
        let _ = ctrl.cmd("DROPTIMEOUTS").await;
        ctrl.set_conf("DisableNetwork=0").await?;
        let _ = ctrl.signal("NEWNYM").await;
        on_log(format!(
            "Switched bridge -> {} {}",
            bridge.bridge_type.label().to_lowercase(),
            bridge.display_endpoint()
        ));
        Ok(())
    }

    pub async fn try_connect_with_bridge<F, P>(
        &mut self,
        bridge: &Bridge,
        timeout_sec: u64,
        mut on_log: F,
        mut on_bootstrap: P,
    ) -> Option<TorConnectOutcome>
    where
        F: FnMut(String),
        P: FnMut(u8, String),
    {
        if let Err(e) = self.ensure_started(bridge, &mut on_log).await {
            on_log(format!("Tor start/switch failed: {e}"));
            return None;
        }

        on_bootstrap(5, format!("Connecting to {}", bridge.display_endpoint()));
        let deadline = Instant::now() + Duration::from_secs(timeout_sec);
        let mut last_pct: u8 = 0;

        loop {
            if Instant::now() >= deadline {
                on_log(format!(
                    "Bootstrap timeout on {} ({timeout_sec}s, max {last_pct}%)",
                    bridge.display_endpoint()
                ));
                return None;
            }
            if let Some(ref mut c) = self.child
                && let Ok(Some(status)) = c.try_wait()
            {
                on_log(format!("Tor exited unexpectedly ({status})"));
                return None;
            }

            let phase_line = match self.control.as_mut() {
                Some(ctrl) => ctrl.get_info("status/bootstrap-phase").await.unwrap_or_default(),
                None => return None,
            };

            if let Some((pct, summary)) = parse_bootstrap_line(&phase_line) {
                if pct > last_pct {
                    last_pct = pct;
                    on_bootstrap(pct, summary);
                }
                if pct >= 100 {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(900)).await;
        }

        let socks_port = self.resolve_socks_port().await.unwrap_or(0);
        if socks_port == 0 {
            on_log("SOCKS5 listener not open".to_string());
            return None;
        }
        self.active_socks_port = Some(socks_port);

        on_bootstrap(98, format!("Verifying exit route via SOCKS5:{socks_port}"));
        on_log(format!(
            "Verifying exit traffic via SOCKS5 127.0.0.1:{socks_port}..."
        ));

        let mut check = socks_probe::verify(socks_port, 12_000).await;
        if !check.ok {
            tokio::time::sleep(Duration::from_secs(2)).await;
            check = socks_probe::verify(socks_port, 12_000).await;
        }

        if !check.ok {
            on_log(format!(
                "Exit check failed on {}: {}",
                bridge.display_endpoint(),
                check.error.unwrap_or_else(|| "unknown".to_string())
            ));
            return None;
        }

        let ip_suffix = check
            .exit_ip
            .as_ref()
            .map(|ip| format!(" exit={ip}"))
            .unwrap_or_default();
        on_log(format!(
            "Verified {} {} socks={socks_port}{ip_suffix} rtt={}ms",
            bridge.bridge_type.label().to_lowercase(),
            bridge.display_endpoint(),
            check.latency_ms.unwrap_or(0)
        ));

        Some(TorConnectOutcome {
            socks_port,
            exit_ip: check.exit_ip,
            check_latency_ms: check.latency_ms,
        })
    }

    async fn resolve_socks_port(&mut self) -> Option<u16> {
        let ctrl = self.control.as_mut()?;
        for _ in 0..16 {
            if let Ok(raw) = ctrl.get_info("net/listeners/socks").await
                && let Some(first) = raw.split_whitespace().next()
            {
                let trimmed = first.trim_matches('"');
                if let Some(m) = LISTENER_PORT_RE.captures_iter(trimmed).last()
                    && let Ok(p) = m[1].parse::<u16>()
                    && p > 0
                {
                    return Some(p);
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        None
    }

    pub async fn stop(&mut self) {
        self.active_socks_port = None;
        if let Some(mut ctrl) = self.control.take() {
            let _ = ctrl.signal("SHUTDOWN").await;
        }
        if let Some(mut child) = self.child.take() {
            let waited = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
            if waited.is_err() {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
        }
        let _ = fs::remove_file(self.paths.control_port_file());
    }
}

fn parse_bootstrap_line(line: &str) -> Option<(u8, String)> {
    let pct = BOOTSTRAP_PROGRESS_RE
        .captures(line)
        .or_else(|| BOOTSTRAP_PCT_RE.captures(line))
        .and_then(|c| c[1].parse::<u32>().ok())?
        .min(100) as u8;
    let summary = BOOTSTRAP_SUMMARY_RE
        .captures(line)
        .map(|c| c[1].to_string())
        .unwrap_or_else(|| "Bootstrapping".to_string());
    Some((pct, summary))
}

fn relative_path(base: &Path, target: &Path) -> Option<std::path::PathBuf> {
    use std::path::{Component, PathBuf};
    let mut base_comps = base.components().peekable();
    let mut target_comps = target.components().peekable();

    let mut common = 0usize;
    while let (Some(bc), Some(tc)) = (base_comps.peek(), target_comps.peek()) {
        if bc == tc {
            base_comps.next();
            target_comps.next();
            common += 1;
        } else {
            break;
        }
    }
    if common == 0 {
        return None;
    }

    let mut result = PathBuf::new();
    for c in base_comps {
        if matches!(c, Component::Normal(_)) {
            result.push("..");
        }
    }
    for c in target_comps {
        result.push(c.as_os_str());
    }
    Some(result)
}
