mod autostart;
mod config;
mod ipc;
mod model;
mod orchestrator;
mod parser;
mod paths;
mod platform;
mod repository;
mod setup;
mod socks_probe;
mod tester;
mod tor;
mod tunnel;

use anyhow::{Context, Result, bail};
use autostart::AutostartMode;
use clap::{Parser, Subcommand, ValueEnum};
use config::AppConfig;
use ipc::IpcResponse;
use model::VpnPhase;
use orchestrator::SharedStatus;
use paths::AppPaths;
use repository::BridgeRepository;
use std::process::Stdio;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Parser)]
#[command(
    name = "netanet",
    version = env!("CARGO_PKG_VERSION"),
    about = "Minimalist CLI VPN client powered by Tor, WebTunnel/obfs4, and system TUN"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Connect to Netanet (system TUN by default, or --socks-only without admin/root)
    Connect {
        /// Run detached in the background
        #[arg(short, long)]
        daemon: bool,
        /// Internal flag used by detached daemon child
        #[arg(long, hide = true)]
        daemon_worker: bool,
        /// Expose local SOCKS5 only without creating a system TUN interface
        #[arg(long)]
        socks_only: bool,
        /// Local SOCKS5 listen port
        #[arg(long)]
        socks_port: Option<u16>,
        /// Language code for mirror ordering (e.g. ru, en, fa, zh)
        #[arg(long)]
        lang: Option<String>,
        /// Force refreshing bridge lists from mirrors
        #[arg(long)]
        refresh: bool,
        /// Enable IPv6 default route through TUN
        #[arg(short = '6', long)]
        ipv6: bool,
        /// Extra IP/CIDR bypass rules (repeatable)
        #[arg(short, long, value_name = "IP/CIDR")]
        bypass: Vec<String>,
        /// Do not auto-download missing Tor/Wintun binaries
        #[arg(long)]
        no_auto_setup: bool,
        /// Suppress stdout log echoing in foreground mode
        #[arg(short, long)]
        quiet: bool,
    },
    /// Stop the running Netanet daemon and tear down the tunnel
    #[command(alias = "stop")]
    Disconnect,
    /// Show current connection state, active bridge, exit IP, and traffic stats
    Status {
        /// Print machine-readable JSON output
        #[arg(long)]
        json: bool,
    },
    /// Print or follow connection and telemetry logs
    Logs {
        /// Follow new log lines live
        #[arg(short, long)]
        follow: bool,
        /// Number of recent lines to show
        #[arg(short = 'n', long, default_value_t = 40)]
        lines: usize,
    },
    /// Download and verify Tor Expert Bundle (+ Wintun on Windows) or configure custom binary paths
    Setup {
        /// Re-download binaries even if already installed
        #[arg(long)]
        force: bool,
        /// Custom path to tor binary
        #[arg(long)]
        tor_path: Option<String>,
        /// Custom path to lyrebird/obfs4proxy binary
        #[arg(long)]
        pt_path: Option<String>,
        /// Custom path to wintun.dll (Windows)
        #[arg(long)]
        wintun_path: Option<String>,
        /// Skip Wintun setup on Windows (for --socks-only usage)
        #[arg(long)]
        skip_wintun: bool,
    },
    /// Manage and test Tor bridge lists across all 3 mirrors
    Bridges {
        #[command(subcommand)]
        action: BridgesAction,
    },
    /// Configure native OS autostart (Task Scheduler / HKCU Run on Windows; systemd / XDG on Linux)
    Autostart {
        #[command(subcommand)]
        action: AutostartAction,
    },
    /// View or modify persistent settings
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Clean up leftover TUN lock/daemon files after an unclean shutdown
    Recover,
    /// Run environment diagnostics (privileges, binaries, TUN driver, network)
    Doctor,
    /// Print Netanet CLI version
    Version,
}

#[derive(Subcommand)]
enum BridgesAction {
    /// List cached bridges
    List,
    /// Fetch latest bridge lists from GitHub / CDN / translate proxy mirrors
    Refresh {
        #[arg(long)]
        lang: Option<String>,
    },
    /// Fetch (if empty) and probe reachability of all bridge lists
    Probe {
        #[arg(long)]
        refresh: bool,
        #[arg(long)]
        limit: Option<usize>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum CliAutostartMode {
    Auto,
    System,
    User,
}

#[derive(Subcommand)]
enum AutostartAction {
    /// Enable autostart at boot/login
    Enable {
        #[arg(long, value_enum, default_value_t = CliAutostartMode::Auto)]
        mode: CliAutostartMode,
        /// Start in SOCKS5-only mode (no elevated privileges required)
        #[arg(long)]
        socks_only: bool,
        /// Enable IPv6 default route
        #[arg(short = '6', long)]
        ipv6: bool,
    },
    /// Disable autostart
    Disable,
    /// Show autostart status
    Status,
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Show current settings
    Show,
    /// Update a setting value
    Set { key: String, value: String },
    /// Reset settings to defaults
    Reset,
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();

    let cli = Cli::parse();
    let paths = AppPaths::resolve()?;
    paths.ensure_dirs()?;

    match cli.command {
        None => {
            show_status(&paths, false).await?;
            println!("\nUse `netanet connect` to start, or `netanet --help` for all commands.");
        }
        Some(Commands::Version) => {
            println!(
                "netanet {} ({}/{})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            );
        }
        Some(Commands::Connect {
            daemon,
            daemon_worker,
            socks_only,
            socks_port,
            lang,
            refresh,
            ipv6,
            bypass,
            no_auto_setup,
            quiet,
        }) => {
            if daemon && !daemon_worker {
                spawn_background(
                    &paths,
                    socks_only,
                    socks_port,
                    lang.as_deref(),
                    refresh,
                    ipv6,
                    &bypass,
                    no_auto_setup,
                )
                .await?;
            } else {
                let mut cfg = AppConfig::load(&paths);
                if let Some(p) = socks_port {
                    cfg.socks_port = p;
                }
                if let Some(l) = lang {
                    cfg.language_code = l.to_lowercase();
                }
                if ipv6 {
                    cfg.ipv6_enabled = true;
                }
                if !bypass.is_empty() {
                    cfg.bypass_cidrs.extend(bypass);
                }
                let use_socks_only = socks_only || cfg.socks_only;
                cfg.sanitize();

                if !use_socks_only && !platform::is_elevated() {
                    bail!(
                        "System TUN requires elevated privileges. {}",
                        platform::elevation_hint()
                    );
                }

                // Warn if previous TUN session did not shut down cleanly
                if paths.tun_lock_file.exists() {
                    eprintln!("WARN: previous TUN lock detected; run `netanet recover` if routes look stale.");
                }

                let bins = if no_auto_setup {
                    setup::discover_binaries(&paths, &cfg).context(
                        "Tor or pluggable transport binary not found. Run `netanet setup` first.",
                    )?
                } else {
                    setup::ensure_ready(&paths, &cfg, !use_socks_only, false, |m| {
                        if !daemon_worker && !quiet {
                            println!("[00%] {m}");
                        }
                    })
                    .await?
                };

                let echo = !daemon_worker && !quiet;
                let mode = if use_socks_only { "socks-only" } else { "tun" };
                let status = SharedStatus::new(&paths, mode, echo);
                let shutdown = CancellationToken::new();

                let ipc_status = status.clone();
                let ipc_shutdown = shutdown.clone();
                let ipc_handle = ipc::spawn_ipc_server(paths.clone(), ipc_shutdown.clone(), move |cmd, lines| {
                    match cmd.as_str() {
                        "status" => IpcResponse::Status {
                            state: ipc_status.snapshot_state(),
                        },
                        "logs" => IpcResponse::Logs {
                            lines: ipc_status.snapshot_logs(lines),
                        },
                        "stop" => {
                            ipc_shutdown.cancel();
                            IpcResponse::Ok {
                                message: "Disconnecting".to_string(),
                            }
                        }
                        other => IpcResponse::Error {
                            message: format!("Unknown command: {other}"),
                        },
                    }
                })
                .await?;

                let sig_shutdown = shutdown.clone();
                tokio::spawn(async move {
                    wait_for_termination_signal().await;
                    sig_shutdown.cancel();
                });

                orchestrator::run_session(
                    paths.clone(),
                    cfg,
                    bins,
                    use_socks_only,
                    refresh,
                    status,
                    shutdown.clone(),
                )
                .await;

                shutdown.cancel();
                let _ = tokio::time::timeout(Duration::from_secs(2), ipc_handle).await;
                ipc::clear_daemon_info(&paths);
            }
        }
        Some(Commands::Disconnect) => {
            match ipc::send_request(&paths, "stop", None).await {
                Ok(IpcResponse::Ok { message }) => println!("{message}"),
                Ok(IpcResponse::Error { message }) => bail!("{message}"),
                Ok(_) => println!("Stop signal sent"),
                Err(e) => bail!("{e}"),
            }
        }
        Some(Commands::Status { json }) => {
            show_status(&paths, json).await?;
        }
        Some(Commands::Logs { follow, lines }) => {
            show_logs(&paths, follow, lines).await?;
        }
        Some(Commands::Setup {
            force,
            tor_path,
            pt_path,
            wintun_path,
            skip_wintun,
        }) => {
            let mut cfg = AppConfig::load(&paths);
            let mut changed = false;
            if let Some(p) = tor_path {
                cfg.tor_path = Some(p);
                changed = true;
            }
            if let Some(p) = pt_path {
                cfg.pt_path = Some(p);
                changed = true;
            }
            if let Some(p) = wintun_path {
                cfg.wintun_path = Some(p);
                changed = true;
            }
            if changed {
                cfg.save(&paths)?;
            }
            let bins = setup::ensure_ready(&paths, &cfg, !skip_wintun, force, |m| {
                println!("{m}");
            })
            .await?;
            println!("Ready:");
            println!("  tor:     {}", bins.tor_exe.display());
            println!(
                "  pt:      {}",
                bins.pt_exe
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "not found".to_string())
            );
            #[cfg(target_os = "windows")]
            println!(
                "  wintun:  {}",
                bins.wintun_dll
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "not installed".to_string())
            );
        }
        Some(Commands::Bridges { action }) => {
            let mut cfg = AppConfig::load(&paths);
            let repo = BridgeRepository::new(paths.clone())?;
            match action {
                BridgesAction::List => {
                    let cached = repo.load_cached();
                    println!(
                        "Cached bridges: wt={}, top100={}, backup_wt={}",
                        cached.meta.webtunnel_count,
                        cached.meta.top100_count,
                        cached.meta.webtunnel_backup_count
                    );
                    for b in cached.bridges.iter().take(40) {
                        println!(
                            "  [{}] {:9} {}",
                            b.source.tag(),
                            b.bridge_type.label(),
                            b.display_endpoint()
                        );
                    }
                    if cached.bridges.len() > 40 {
                        println!("  ... and {} more", cached.bridges.len() - 40);
                    }
                }
                BridgesAction::Refresh { lang } => {
                    if let Some(l) = lang {
                        cfg.language_code = l.to_lowercase();
                    }
                    let res = repo.fetch_latest(&cfg, |m| println!("{m}")).await;
                    for w in res.warnings {
                        eprintln!("WARN: {w}");
                    }
                    println!(
                        "Total: {} (wt={}, top100={}, backup_wt={})",
                        res.bridges.len(),
                        res.meta.webtunnel_count,
                        res.meta.top100_count,
                        res.meta.webtunnel_backup_count
                    );
                }
                BridgesAction::Probe { refresh, limit } => {
                    let loaded = if refresh || repo.load_cached().bridges.is_empty() {
                        repo.fetch_latest(&cfg, |m| println!("{m}")).await
                    } else {
                        repo.load_cached()
                    };
                    let slice = if let Some(n) = limit {
                        &loaded.bridges[..n.min(loaded.bridges.len())]
                    } else {
                        &loaded.bridges
                    };
                    println!("Probing {} bridges...", slice.len());
                    let mut ok_count = 0usize;
                    tester::probe_all(slice, cfg.probe_timeout_ms, 8, |b, res| {
                        if res.reachable {
                            ok_count += 1;
                            println!(
                                "OK   [{}] {} {}ms",
                                b.source.tag(),
                                b.display_endpoint(),
                                res.latency_ms.unwrap_or(0)
                            );
                        } else {
                            println!(
                                "FAIL [{}] {} ({})",
                                b.source.tag(),
                                b.display_endpoint(),
                                res.error.as_deref().unwrap_or("unreachable")
                            );
                        }
                    })
                    .await;
                    println!("Reachable: {ok_count}/{}", slice.len());
                }
            }
        }
        Some(Commands::Autostart { action }) => match action {
            AutostartAction::Enable {
                mode,
                socks_only,
                ipv6,
            } => {
                let m = match mode {
                    CliAutostartMode::Auto => AutostartMode::Auto,
                    CliAutostartMode::System => AutostartMode::System,
                    CliAutostartMode::User => AutostartMode::User,
                };
                println!("{}", autostart::enable(m, socks_only, ipv6)?);
            }
            AutostartAction::Disable => {
                println!("{}", autostart::disable()?);
            }
            AutostartAction::Status => {
                let st = autostart::status();
                println!(
                    "Autostart: {} ({})",
                    if st.enabled { "enabled" } else { "disabled" },
                    st.mechanism
                );
                if !st.detail.is_empty() {
                    println!("  {}", st.detail);
                }
            }
        },
        Some(Commands::Config { action }) => {
            let mut cfg = AppConfig::load(&paths);
            match action {
                ConfigAction::Show => {
                    println!("{}", serde_json::to_string_pretty(&cfg)?);
                }
                ConfigAction::Set { key, value } => {
                    cfg.set_kv(&key, &value)?;
                    cfg.save(&paths)?;
                    println!("Updated {key}");
                }
                ConfigAction::Reset => {
                    let mut fresh = AppConfig::default();
                    fresh.save(&paths)?;
                    println!("Reset settings to defaults ({})", paths.settings_file.display());
                }
            }
        }
        Some(Commands::Recover) => {
            for msg in platform::recover_stale_state(&paths)? {
                println!("{msg}");
            }
        }
        Some(Commands::Doctor) => {
            run_doctor(&paths);
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn spawn_background(
    paths: &AppPaths,
    socks_only: bool,
    socks_port: Option<u16>,
    lang: Option<&str>,
    refresh: bool,
    ipv6: bool,
    bypass: &[String],
    no_auto_setup: bool,
) -> Result<()> {
    if ipc::send_request(paths, "status", None).await.is_ok() {
        bail!("Netanet daemon is already running. Use `netanet status` or `netanet disconnect`.");
    }

    let exe = std::env::current_exe().context("Failed to locate current executable")?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("connect").arg("--daemon-worker");
    if socks_only {
        cmd.arg("--socks-only");
    }
    if let Some(p) = socks_port {
        cmd.arg("--socks-port").arg(p.to_string());
    }
    if let Some(l) = lang {
        cmd.arg("--lang").arg(l);
    }
    if refresh {
        cmd.arg("--refresh");
    }
    if ipv6 {
        cmd.arg("--ipv6");
    }
    for b in bypass {
        cmd.arg("--bypass").arg(b);
    }
    if no_auto_setup {
        cmd.arg("--no-auto-setup");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    let child = cmd.spawn().context("Failed to spawn background daemon")?;
    let pid = child.id();

    // Wait briefly until IPC endpoint is up
    for _ in 0..30 {
        if ipc::send_request(paths, "status", None).await.is_ok() {
            println!("Netanet daemon started (pid {pid}). Use `netanet status` or `netanet logs -f`.");
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    println!("Netanet daemon spawned (pid {pid}); check `netanet logs` if it is still initializing.");
    Ok(())
}

async fn show_status(paths: &AppPaths, as_json: bool) -> Result<()> {
    match ipc::send_request(paths, "status", None).await {
        Ok(IpcResponse::Status { state }) => {
            if as_json {
                println!("{}", serde_json::to_string_pretty(&state)?);
                return Ok(());
            }
            println!("State:    {} ({}%)", state.phase.label(), state.progress_percent);
            println!("Mode:     {}", state.mode);
            if let Some(ip) = state.exit_ip {
                println!("Exit IP:  {ip}");
            }
            if let Some(port) = state.socks_port {
                println!("SOCKS5:   127.0.0.1:{port}");
            }
            if let Some(b) = state.active_bridge {
                println!("Bridge:   {} {}", b.bridge_type.label(), b.display_endpoint());
            }
            if state.phase == VpnPhase::Connected {
                let total_mb = (state.traffic.rx_bytes + state.traffic.tx_bytes) as f64 / (1024.0 * 1024.0);
                println!(
                    "Traffic:  rx {:.1} KB/s · tx {:.1} KB/s · total {:.2} MB",
                    state.traffic.rx_speed_bps as f64 / 1024.0,
                    state.traffic.tx_speed_bps as f64 / 1024.0,
                    total_mb
                );
            }
            if let Some(err) = state.error_message {
                println!("Error:    {err}");
            }
        }
        Ok(IpcResponse::Error { message }) => bail!("{message}"),
        _ => {
            if as_json {
                let st = model::VpnState::default();
                println!("{}", serde_json::to_string_pretty(&st)?);
            } else {
                println!("State:    Disconnected");
            }
        }
    }
    if !as_json {
        let auto = autostart::status();
        println!(
            "Autostart: {} ({})",
            if auto.enabled { "enabled" } else { "disabled" },
            auto.mechanism
        );
    }
    Ok(())
}

async fn show_logs(paths: &AppPaths, follow: bool, lines: usize) -> Result<()> {
    let mut printed: Vec<String> = Vec::new();
    match ipc::send_request(paths, "logs", Some(lines)).await {
        Ok(IpcResponse::Logs { lines: live }) => {
            for l in &live {
                println!("{l}");
            }
            printed = live;
        }
        _ => {
            if let Ok(raw) = std::fs::read_to_string(&paths.log_file) {
                let all: Vec<&str> = raw.lines().collect();
                let start = all.len().saturating_sub(lines);
                for l in &all[start..] {
                    println!("{l}");
                }
            } else {
                println!("No logs yet.");
            }
        }
    }

    if follow {
        let mut last_tail = printed.last().cloned();
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            match ipc::send_request(paths, "logs", Some(50)).await {
                Ok(IpcResponse::Logs { lines: live }) => {
                    let start_idx = last_tail
                        .as_ref()
                        .and_then(|t| live.iter().rposition(|x| x == t))
                        .map(|i| i + 1)
                        .unwrap_or(0);
                    for l in &live[start_idx..] {
                        println!("{l}");
                    }
                    if let Some(last) = live.last() {
                        last_tail = Some(last.clone());
                    }
                }
                _ => break,
            }
        }
    }
    Ok(())
}

fn run_doctor(paths: &AppPaths) {
    let cfg = AppConfig::load(paths);
    let bins = setup::discover_binaries(paths, &cfg);
    let auto = autostart::status();

    println!("Netanet v{} ({}/{})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    println!("Data dir:   {}", paths.data_dir.display());
    println!(
        "Privileges: {}",
        if platform::is_elevated() {
            "elevated (system TUN ready)"
        } else {
            "standard user (SOCKS5-only; elevate for TUN)"
        }
    );
    match bins {
        Some(b) => {
            println!("Tor:        {}", b.tor_exe.display());
            println!(
                "PT binary:  {}",
                b.pt_exe
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "MISSING (run `netanet setup`)".to_string())
            );
            #[cfg(target_os = "windows")]
            println!(
                "Wintun:     {}",
                b.wintun_dll
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "MISSING (run `netanet setup`)".to_string())
            );
        }
        None => {
            println!("Tor:        MISSING (run `netanet setup`)");
        }
    }
    #[cfg(target_os = "linux")]
    println!(
        "/dev/net/tun: {}",
        if std::path::Path::new("/dev/net/tun").exists() {
            "present"
        } else {
            "MISSING"
        }
    );
    println!(
        "Autostart:  {} ({})",
        if auto.enabled { "enabled" } else { "disabled" },
        auto.mechanism
    );
    println!(
        "Stale lock: {}",
        if paths.tun_lock_file.exists() {
            "YES (run `netanet recover`)"
        } else {
            "no"
        }
    );
}

async fn wait_for_termination_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        let mut sigint = signal(SignalKind::interrupt()).ok();
        tokio::select! {
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {},
            _ = async {
                if let Some(ref mut s) = sigint {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {},
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
