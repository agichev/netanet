use crate::autostart::{self, AutostartMode};
use crate::config::AppConfig;
use crate::ipc::{self, IpcResponse};
use crate::model::VpnPhase;
use crate::orchestrator::SharedStatus;
use crate::paths::AppPaths;
use crate::platform;
use crate::repository::BridgeRepository;
use crate::setup;
use crate::tester;
use anyhow::Result;
use std::io::{self, BufRead, Write};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const TELEGRAM_URL: &str = "https://t.me/netanetbaza";
const BLUESKY_URL: &str = "https://bsky.app/profile/netanet.org";
const GITHUB_URL: &str = "https://github.com/agichev/netanet";

const LOGO: &str = r#"
  _   _ _____ _____   _    _   _ _____ _____
 | \ | | ____|_   _| / \  | \ | | ____|_   _|
 |  \| |  _|   | |  / _ \ |  \| |  _|   | |
 | |\  | |___  | | / ___ \| |\  | |___  | |
 |_| \_|_____| |_|/_/   \_\_| \_|_____| |_|
"#;

const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";
const WHITE: &str = "\x1b[97m";
const GRAY: &str = "\x1b[37m";
const GREEN: &str = "\x1b[92m";
const YELLOW: &str = "\x1b[93m";
const RED: &str = "\x1b[91m";

pub fn enable_ansi_colors() {
    #[cfg(target_os = "windows")]
    {
        // Enable ENABLE_VIRTUAL_TERMINAL_PROCESSING (0x0004) on stdout without extra dependencies.
        const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
        const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
        unsafe extern "system" {
            fn GetStdHandle(n_std_handle: u32) -> *mut std::ffi::c_void;
            fn GetConsoleMode(h_console_handle: *mut std::ffi::c_void, lp_mode: *mut u32) -> i32;
            fn SetConsoleMode(h_console_handle: *mut std::ffi::c_void, dw_mode: u32) -> i32;
        }
        unsafe {
            let handle = GetStdHandle(STD_OUTPUT_HANDLE);
            if !handle.is_null() {
                let mut mode: u32 = 0;
                if GetConsoleMode(handle, &mut mode) != 0 {
                    let _ = SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
                }
            }
        }
    }
}

/// Formats an OSC-8 clickable hyperlink supported by Windows Terminal, modern PowerShell,
/// VS Code, GNOME Terminal, Kitty, iTerm2, Alacritty, etc.
fn osc8_link(url: &str, label: &str) -> String {
    format!("\x1b]8;;{url}\x1b\\{label}\x1b]8;;\x1b\\")
}

pub async fn run_interactive_shell(paths: &AppPaths) -> Result<()> {
    enable_ansi_colors();
    clear_screen();
    print_banner(paths).await;
    print_menu();

    let stdin = io::stdin();
    let mut line = String::new();

    loop {
        print!("\n{BOLD}{WHITE}netanet{RESET}{DIM}>{RESET} ");
        let _ = io::stdout().flush();

        line.clear();
        let n = stdin.lock().read_line(&mut line)?;
        if n == 0 {
            break;
        }

        let input = line.trim();
        if input.is_empty() {
            continue;
        }

        let parts: Vec<&str> = input.split_whitespace().collect();
        let cmd = parts[0].to_lowercase();
        let rest = &parts[1..];

        match cmd.as_str() {
            "1" | "connect" | "start" | "up" => {
                if let Err(e) = handle_connect_interactive(paths, rest).await {
                    println!("{RED}Error:{RESET} {e}");
                }
            }
            "2" | "disconnect" | "stop" | "down" => {
                match ipc::send_request(paths, "stop", None).await {
                    Ok(IpcResponse::Ok { message }) => println!("{GREEN}{message}{RESET}"),
                    Ok(IpcResponse::Error { message }) => println!("{RED}Error:{RESET} {message}"),
                    Ok(_) => println!("{GREEN}Stop signal sent{RESET}"),
                    Err(e) => println!("{YELLOW}{e}{RESET}"),
                }
            }
            "3" | "status" | "st" => {
                if let Err(e) = crate::show_status(paths, rest.contains(&"--json")).await {
                    println!("{RED}Error:{RESET} {e}");
                }
            }
            "4" | "logs" | "log" => {
                let follow = rest.contains(&"-f") || rest.contains(&"--follow");
                let lines_n = rest
                    .windows(2)
                    .find(|w| w[0] == "-n" || w[0] == "--lines")
                    .and_then(|w| w[1].parse::<usize>().ok())
                    .unwrap_or(30);
                if let Err(e) = crate::show_logs(paths, follow, lines_n).await {
                    println!("{RED}Error:{RESET} {e}");
                }
            }
            "5" | "bridges" => {
                handle_bridges_interactive(paths, rest).await;
            }
            "6" | "autostart" => {
                handle_autostart_interactive(rest);
            }
            "7" | "setup" => {
                let force = rest.contains(&"--force");
                let skip_wintun = rest.contains(&"--skip-wintun");
                let cfg = AppConfig::load(paths);
                match setup::ensure_ready(paths, &cfg, !skip_wintun, force, |m| println!("{DIM}{m}{RESET}")).await {
                    Ok(bins) => {
                        println!("{GREEN}Ready:{RESET}");
                        println!("  tor:    {}", bins.tor_exe.display());
                        println!(
                            "  pt:     {}",
                            bins.pt_exe.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "missing".into())
                        );
                        #[cfg(target_os = "windows")]
                        println!(
                            "  wintun: {}",
                            bins.wintun_dll.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "not installed".into())
                        );
                    }
                    Err(e) => println!("{RED}Setup failed:{RESET} {e}"),
                }
            }
            "8" | "doctor" => {
                crate::run_doctor(paths);
            }
            "9" | "config" => {
                handle_config_interactive(paths, rest);
            }
            "recover" => {
                match platform::recover_stale_state(paths) {
                    Ok(msgs) => {
                        for m in msgs {
                            println!("{m}");
                        }
                    }
                    Err(e) => println!("{RED}Error:{RESET} {e}"),
                }
            }
            "h" | "help" | "?" => {
                print_help();
            }
            "clear" | "cls" => {
                clear_screen();
                print_banner(paths).await;
                print_menu();
            }
            "version" | "ver" => {
                println!(
                    "netanet {} ({}/{})",
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS,
                    std::env::consts::ARCH
                );
            }
            "q" | "quit" | "exit" => {
                println!("{DIM}Bye.{RESET}");
                break;
            }
            other => {
                println!(
                    "{YELLOW}Unknown command '{other}'.{RESET} Type {BOLD}help{RESET} or a menu number (1-9)."
                );
            }
        }
    }

    Ok(())
}

fn clear_screen() {
    print!("\x1b[2J\x1b[H");
    let _ = io::stdout().flush();
}

async fn print_banner(paths: &AppPaths) {
    print!("{BOLD}{WHITE}{LOGO}{RESET}");
    println!(
        "  {DIM}v{} · {}/{}{RESET}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );

    let (dot, state_text) = match ipc::send_request(paths, "status", None).await {
        Ok(IpcResponse::Status { state }) => match state.phase {
            VpnPhase::Connected => {
                let ip = state
                    .exit_ip
                    .map(|i| format!(" · {i}"))
                    .unwrap_or_default();
                (
                    format!("{GREEN}●{RESET}"),
                    format!("{GREEN}Connected{RESET}{DIM} ({}{ip}){RESET}", state.mode),
                )
            }
            p if p.is_busy() => (
                format!("{YELLOW}◐{RESET}"),
                format!("{YELLOW}{} ({}%){RESET}", p.label(), state.progress_percent),
            ),
            VpnPhase::Error => (
                format!("{RED}●{RESET}"),
                format!(
                    "{RED}Error{RESET}{DIM} ({}){RESET}",
                    state.error_message.unwrap_or_default()
                ),
            ),
            _ => (format!("{DIM}○{RESET}"), format!("{GRAY}Disconnected{RESET}")),
        },
        _ => (format!("{DIM}○{RESET}"), format!("{GRAY}Disconnected{RESET}")),
    };

    let priv_label = if platform::is_elevated() {
        format!("{GREEN}elevated (TUN ready){RESET}")
    } else {
        format!("{YELLOW}standard user (SOCKS5 only){RESET}")
    };

    let auto = autostart::status();
    let auto_label = if auto.enabled {
        format!("{GREEN}on{RESET}{DIM} ({}){RESET}", auto.mechanism)
    } else {
        format!("{DIM}off{RESET}")
    };

    println!();
    println!("  {dot} {state_text}");
    println!("  {DIM}Privileges:{RESET} {priv_label}   {DIM}Autostart:{RESET} {auto_label}");
    println!();
    println!(
        "  {DIM}Telegram:{RESET}  {WHITE}{}{RESET}",
        osc8_link(TELEGRAM_URL, TELEGRAM_URL)
    );
    println!(
        "  {DIM}Bluesky:{RESET}   {WHITE}{}{RESET}",
        osc8_link(BLUESKY_URL, BLUESKY_URL)
    );
    println!(
        "  {DIM}Source:{RESET}    {WHITE}{}{RESET}",
        osc8_link(GITHUB_URL, GITHUB_URL)
    );
    println!();
}

fn print_menu() {
    println!("  {BOLD}{WHITE}Actions{RESET}");
    println!("  {WHITE}1{RESET}  connect      {DIM}Start VPN (TUN when elevated, or --socks-only){RESET}");
    println!("  {WHITE}2{RESET}  disconnect   {DIM}Stop running daemon and close tunnel{RESET}");
    println!("  {WHITE}3{RESET}  status       {DIM}Show connection state, exit IP & traffic{RESET}");
    println!("  {WHITE}4{RESET}  logs         {DIM}Show logs (use 'logs -f' to follow live){RESET}");
    println!("  {WHITE}5{RESET}  bridges      {DIM}Refresh and probe bridge mirrors{RESET}");
    println!("  {WHITE}6{RESET}  autostart    {DIM}Enable, disable, or inspect OS autostart{RESET}");
    println!("  {WHITE}7{RESET}  setup        {DIM}Download & verify Tor Expert Bundle / Wintun{RESET}");
    println!("  {WHITE}8{RESET}  doctor       {DIM}Run system diagnostics{RESET}");
    println!("  {WHITE}9{RESET}  config       {DIM}View or change persistent settings{RESET}");
    println!("  {WHITE}h{RESET}  help         {DIM}Full command reference{RESET}");
    println!("  {WHITE}q{RESET}  quit         {DIM}Exit this console{RESET}");
}

fn print_help() {
    println!();
    println!("{BOLD}{WHITE}Interactive & CLI Commands{RESET}");
    println!("  connect [--daemon] [--socks-only] [--socks-port N] [--lang ru] [--refresh] [--ipv6]");
    println!("  disconnect                         Stop background daemon");
    println!("  status [--json]                    Show live connection info");
    println!("  logs [-n N] [-f]                   Print or follow connection logs");
    println!("  bridges [list|refresh|probe]       Manage and probe all 3 bridge sources");
    println!("  autostart [status|enable|disable]  Configure native boot/login autostart");
    println!("  setup [--force] [--skip-wintun]    Install & SHA-256-verify Tor + Wintun");
    println!("  config [show|set <k> <v>|reset]    Manage persistent settings");
    println!("  recover                            Clear stale lock/daemon state");
    println!("  doctor                             Check privileges, binaries & TUN driver");
    println!("  clear                              Redraw welcome screen");
    println!("  quit / exit                        Close this interactive console");
    println!();
    println!("{DIM}Links (Ctrl+Click in most terminals):{RESET}");
    println!("  Telegram: {}", osc8_link(TELEGRAM_URL, TELEGRAM_URL));
    println!("  Bluesky:  {}", osc8_link(BLUESKY_URL, BLUESKY_URL));
    println!("  GitHub:   {}", osc8_link(GITHUB_URL, GITHUB_URL));
}

async fn handle_connect_interactive(paths: &AppPaths, args: &[&str]) -> Result<()> {
    let mut socks_only = args.contains(&"--socks-only");
    let daemon = args.contains(&"--daemon") || args.contains(&"-d");
    let refresh = args.contains(&"--refresh");
    let ipv6 = args.contains(&"--ipv6") || args.contains(&"-6");
    let socks_port = args
        .windows(2)
        .find(|w| w[0] == "--socks-port")
        .and_then(|w| w[1].parse::<u16>().ok());
    let lang = args
        .windows(2)
        .find(|w| w[0] == "--lang")
        .map(|w| w[1].to_string());

    let mut cfg = AppConfig::load(paths);
    if let Some(p) = socks_port {
        cfg.socks_port = p;
    }
    if let Some(ref l) = lang {
        cfg.language_code = l.to_lowercase();
    }
    if ipv6 {
        cfg.ipv6_enabled = true;
    }
    socks_only = socks_only || cfg.socks_only;
    cfg.sanitize();

    if !socks_only && !platform::is_elevated() {
        println!(
            "{YELLOW}System TUN requires elevated privileges ({}).{RESET}",
            if cfg!(target_os = "windows") {
                "Run as Administrator"
            } else {
                "sudo / CAP_NET_ADMIN"
            }
        );
        print!("Start in {BOLD}SOCKS5-only{RESET} mode (127.0.0.1:{}) instead? [Y/n]: ", cfg.socks_port);
        let _ = io::stdout().flush();
        let mut ans = String::new();
        io::stdin().read_line(&mut ans)?;
        let ans = ans.trim().to_lowercase();
        if ans.is_empty() || ans == "y" || ans == "yes" || ans == "д" || ans == "да" {
            socks_only = true;
        } else {
            return Ok(());
        }
    }

    if daemon {
        crate::spawn_background(
            paths,
            socks_only,
            socks_port,
            lang.as_deref(),
            refresh,
            ipv6,
            &[],
            false,
        )
        .await?;
        return Ok(());
    }

    let bins = setup::ensure_ready(paths, &cfg, !socks_only, false, |m| {
        println!("[00%] {m}");
    })
    .await?;

    let mode = if socks_only { "socks-only" } else { "tun" };
    let status = SharedStatus::new(paths, mode, true);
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

    println!("{DIM}Press Ctrl+C to disconnect and return to the menu.{RESET}");
    let sig_shutdown = shutdown.clone();
    let sig_task = tokio::spawn(async move {
        crate::wait_for_termination_signal().await;
        sig_shutdown.cancel();
    });

    crate::orchestrator::run_session(
        paths.clone(),
        cfg,
        bins,
        socks_only,
        refresh,
        status,
        shutdown.clone(),
    )
    .await;

    sig_task.abort();
    shutdown.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(2), ipc_handle).await;
    ipc::clear_daemon_info(paths);
    Ok(())
}

async fn handle_bridges_interactive(paths: &AppPaths, args: &[&str]) {
    let cfg = AppConfig::load(paths);
    let Ok(repo) = BridgeRepository::new(paths.clone()) else {
        println!("{RED}Failed to initialize bridge repository{RESET}");
        return;
    };
    let sub = args.first().copied().unwrap_or("refresh").to_lowercase();
    match sub.as_str() {
        "list" => {
            let cached = repo.load_cached();
            println!(
                "Cached bridges: wt={}, top100={}, backup_wt={}",
                cached.meta.webtunnel_count,
                cached.meta.top100_count,
                cached.meta.webtunnel_backup_count
            );
            for b in cached.bridges.iter().take(25) {
                println!(
                    "  [{}] {:9} {}",
                    b.source.tag(),
                    b.bridge_type.label(),
                    b.display_endpoint()
                );
            }
        }
        "probe" => {
            let loaded = if repo.load_cached().bridges.is_empty() {
                repo.fetch_latest(&cfg, |m| println!("{DIM}{m}{RESET}")).await
            } else {
                repo.load_cached()
            };
            let limit = args
                .windows(2)
                .find(|w| w[0] == "--limit")
                .and_then(|w| w[1].parse::<usize>().ok())
                .unwrap_or(12);
            let slice = &loaded.bridges[..limit.min(loaded.bridges.len())];
            println!("Probing {} bridges...", slice.len());
            let mut ok = 0usize;
            tester::probe_all(slice, cfg.probe_timeout_ms, 8, |b, res| {
                if res.reachable {
                    ok += 1;
                    println!(
                        "{GREEN}OK  {RESET} [{}] {} {}ms",
                        b.source.tag(),
                        b.display_endpoint(),
                        res.latency_ms.unwrap_or(0)
                    );
                } else {
                    println!(
                        "{DIM}FAIL{RESET} [{}] {} ({})",
                        b.source.tag(),
                        b.display_endpoint(),
                        res.error.as_deref().unwrap_or("unreachable")
                    );
                }
            })
            .await;
            println!("Reachable: {ok}/{}", slice.len());
        }
        _ => {
            let res = repo.fetch_latest(&cfg, |m| println!("{DIM}{m}{RESET}")).await;
            for w in res.warnings {
                println!("{YELLOW}WARN:{RESET} {w}");
            }
            println!(
                "Total: {} (wt={}, top100={}, backup_wt={})",
                res.bridges.len(),
                res.meta.webtunnel_count,
                res.meta.top100_count,
                res.meta.webtunnel_backup_count
            );
        }
    }
}

fn handle_autostart_interactive(args: &[&str]) {
    let sub = args.first().copied().unwrap_or("status").to_lowercase();
    match sub.as_str() {
        "enable" | "on" => {
            let socks_only = args.contains(&"--socks-only") || !platform::is_elevated();
            let mode = if platform::is_elevated() && !socks_only {
                AutostartMode::System
            } else {
                AutostartMode::User
            };
            match autostart::enable(mode, socks_only, args.contains(&"--ipv6")) {
                Ok(msg) => println!("{GREEN}{msg}{RESET}"),
                Err(e) => println!("{RED}Error:{RESET} {e}"),
            }
        }
        "disable" | "off" => match autostart::disable() {
            Ok(msg) => println!("{GREEN}{msg}{RESET}"),
            Err(e) => println!("{RED}Error:{RESET} {e}"),
        },
        _ => {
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
    }
}

fn handle_config_interactive(paths: &AppPaths, args: &[&str]) {
    let mut cfg = AppConfig::load(paths);
    match args.first().copied().unwrap_or("show").to_lowercase().as_str() {
        "set" if args.len() >= 3 => {
            let key = args[1];
            let val = args[2..].join(" ");
            match cfg.set_kv(key, &val).and_then(|_| cfg.save(paths)) {
                Ok(()) => println!("{GREEN}Updated {key}{RESET}"),
                Err(e) => println!("{RED}Error:{RESET} {e}"),
            }
        }
        "reset" => {
            let mut fresh = AppConfig::default();
            match fresh.save(paths) {
                Ok(()) => println!("{GREEN}Settings reset to defaults{RESET}"),
                Err(e) => println!("{RED}Error:{RESET} {e}"),
            }
        }
        _ => {
            if let Ok(json) = serde_json::to_string_pretty(&cfg) {
                println!("{json}");
            }
        }
    }
}
