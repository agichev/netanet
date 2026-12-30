use anyhow::{Context, Result, bail};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutostartMode {
    Auto,
    System,
    User,
}

#[derive(Debug, Clone)]
pub struct AutostartStatus {
    pub enabled: bool,
    pub mechanism: String,
    pub detail: String,
}

pub fn enable(mode: AutostartMode, socks_only: bool, ipv6: bool) -> Result<String> {
    let exe = std::env::current_exe().context("Failed to locate current executable")?;
    let mut args = vec!["connect", "--daemon"];
    if socks_only {
        args.push("--socks-only");
    }
    if ipv6 {
        args.push("--ipv6");
    }

    #[cfg(target_os = "windows")]
    {
        enable_windows(&exe, &args, mode, socks_only)
    }

    #[cfg(target_os = "linux")]
    {
        enable_linux(&exe, &args, mode)
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        let _ = (exe, args, mode);
        bail!("Autostart is only implemented for Windows and Linux");
    }
}

pub fn disable() -> Result<String> {
    #[cfg(target_os = "windows")]
    {
        disable_windows()
    }

    #[cfg(target_os = "linux")]
    {
        disable_linux()
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        bail!("Autostart is only implemented for Windows and Linux");
    }
}

pub fn status() -> AutostartStatus {
    #[cfg(target_os = "windows")]
    {
        status_windows()
    }

    #[cfg(target_os = "linux")]
    {
        status_linux()
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        AutostartStatus {
            enabled: false,
            mechanism: "unsupported".to_string(),
            detail: String::new(),
        }
    }
}

#[cfg(target_os = "windows")]
const WIN_TASK_NAME: &str = "NetanetVPN";
#[cfg(target_os = "windows")]
const WIN_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(target_os = "windows")]
const WIN_RUN_VALUE: &str = "NetanetVPN";

#[cfg(target_os = "windows")]
fn enable_windows(
    exe: &std::path::Path,
    args: &[&str],
    mode: AutostartMode,
    socks_only: bool,
) -> Result<String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let cmdline = format!("\"{}\" {}", exe.display(), args.join(" "));
    let elevated = crate::platform::is_elevated();
    let use_task_scheduler = match mode {
        AutostartMode::System => true,
        AutostartMode::User => false,
        AutostartMode::Auto => elevated && !socks_only,
    };

    if use_task_scheduler {
        if !elevated {
            bail!(
                "System autostart (Task Scheduler with elevated TUN privileges) requires Administrator. Run as Admin, or use `netanet autostart enable --mode user --socks-only`."
            );
        }
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let output = Command::new("schtasks")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/Create",
                "/TN",
                WIN_TASK_NAME,
                "/TR",
                &cmdline,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ])
            .output()
            .context("Failed to execute schtasks")?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            bail!("schtasks failed: {}", err.trim());
        }
        // Clean any old HKCU Run entry so it doesn't double-launch
        if let Ok(hkcu) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
            WIN_RUN_KEY,
            winreg::enums::KEY_SET_VALUE,
        ) {
            let _ = hkcu.delete_value(WIN_RUN_VALUE);
        }
        Ok(format!(
            "Autostart enabled via Windows Task Scheduler ('{WIN_TASK_NAME}', ONLOGON, HIGHEST): {cmdline}"
        ))
    } else {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(WIN_RUN_KEY)
            .context("Failed to open HKCU Run registry key")?;
        key.set_value(WIN_RUN_VALUE, &cmdline)
            .context("Failed to write HKCU Run value")?;
        Ok(format!(
            "Autostart enabled via HKCU\\{WIN_RUN_KEY}\\{WIN_RUN_VALUE}: {cmdline}"
        ))
    }
}

#[cfg(target_os = "windows")]
fn disable_windows() -> Result<String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut removed = Vec::new();
    let st = Command::new("schtasks")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/Delete", "/TN", WIN_TASK_NAME, "/F"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if st.is_ok_and(|s| s.success()) {
        removed.push(format!("Task Scheduler '{WIN_TASK_NAME}'"));
    }

    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        WIN_RUN_KEY,
        winreg::enums::KEY_SET_VALUE,
    ) && key.delete_value(WIN_RUN_VALUE).is_ok()
    {
        removed.push(format!("HKCU Run '{WIN_RUN_VALUE}'"));
    }

    if removed.is_empty() {
        Ok("Autostart was not enabled.".to_string())
    } else {
        Ok(format!("Autostart disabled (removed: {}).", removed.join(", ")))
    }
}

#[cfg(target_os = "windows")]
fn status_windows() -> AutostartStatus {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let task_ok = Command::new("schtasks")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/Query", "/TN", WIN_TASK_NAME])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if task_ok {
        return AutostartStatus {
            enabled: true,
            mechanism: "task-scheduler".to_string(),
            detail: format!("Task '{WIN_TASK_NAME}' (ONLOGON, HIGHEST)"),
        };
    }

    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(WIN_RUN_KEY)
        && let Ok(val) = key.get_value::<String, _>(WIN_RUN_VALUE)
    {
        return AutostartStatus {
            enabled: true,
            mechanism: "hkcu-run".to_string(),
            detail: val,
        };
    }

    AutostartStatus {
        enabled: false,
        mechanism: "none".to_string(),
        detail: String::new(),
    }
}

#[cfg(target_os = "linux")]
fn enable_linux(exe: &std::path::Path, args: &[&str], mode: AutostartMode) -> Result<String> {
    use std::fs;
    let is_root = unsafe { libc::geteuid() == 0 };
    let use_system = match mode {
        AutostartMode::System => true,
        AutostartMode::User => false,
        AutostartMode::Auto => is_root,
    };

    // Foreground inside systemd (drop --daemon so systemd supervises process directly)
    let fg_args: Vec<&str> = args.iter().copied().filter(|a| *a != "--daemon").collect();
    let exec_line = format!("{} {}", exe.display(), fg_args.join(" "));

    if use_system {
        if !is_root {
            bail!("System systemd service requires root (sudo). Use --mode user for user-level autostart.");
        }
        let unit_path = std::path::Path::new("/etc/systemd/system/netanet.service");
        let unit = format!(
            "[Unit]\n\
             Description=Netanet VPN Client (Tor + WebTunnel + TUN)\n\
             After=network-online.target\n\
             Wants=network-online.target\n\
             \n\
             [Service]\n\
             Type=simple\n\
             ExecStart={exec_line}\n\
             Restart=on-failure\n\
             RestartSec=5\n\
             AmbientCapabilities=CAP_NET_ADMIN CAP_NET_BIND_SERVICE\n\
             CapabilityBoundingSet=CAP_NET_ADMIN CAP_NET_BIND_SERVICE\n\
             NoNewPrivileges=true\n\
             \n\
             [Install]\n\
             WantedBy=multi-user.target\n"
        );
        fs::write(unit_path, unit)?;
        let reloaded = Command::new("systemctl").args(["daemon-reload"]).status();
        let enabled = Command::new("systemctl")
            .args(["enable", "netanet.service"])
            .status();
        if reloaded.is_ok_and(|s| s.success()) && enabled.is_ok_and(|s| s.success()) {
            Ok(format!("Autostart enabled via systemd ({})", unit_path.display()))
        } else {
            Ok(format!(
                "Wrote systemd unit {} (systemctl not active in this environment; enable manually with `systemctl enable --now netanet`)",
                unit_path.display()
            ))
        }
    } else {
        let cfg_dir = dirs::config_dir()
            .unwrap_or_else(|| std::path::PathBuf::from(".config"));
        let unit_dir = cfg_dir.join("systemd").join("user");
        fs::create_dir_all(&unit_dir)?;
        let unit_path = unit_dir.join("netanet.service");
        let unit = format!(
            "[Unit]\n\
             Description=Netanet VPN Client (user)\n\
             After=network-online.target\n\
             \n\
             [Service]\n\
             Type=simple\n\
             ExecStart={exec_line}\n\
             Restart=on-failure\n\
             RestartSec=5\n\
             \n\
             [Install]\n\
             WantedBy=default.target\n"
        );
        fs::write(&unit_path, unit)?;

        let desktop_dir = cfg_dir.join("autostart");
        fs::create_dir_all(&desktop_dir)?;
        let desktop_path = desktop_dir.join("netanet.desktop");
        let desktop = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Netanet\n\
             Exec={} {}\n\
             Hidden=false\n\
             NoDisplay=true\n\
             X-GNOME-Autostart-enabled=true\n",
            exe.display(),
            args.join(" ")
        );
        fs::write(&desktop_path, desktop)?;

        let user_ctl = Command::new("systemctl")
            .args(["--user", "enable", "netanet.service"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if user_ctl.is_ok_and(|s| s.success()) {
            Ok(format!(
                "Autostart enabled via systemd --user ({}) and XDG autostart ({})",
                unit_path.display(),
                desktop_path.display()
            ))
        } else {
            Ok(format!(
                "Autostart configured via {} and {} (enable systemd user unit with `systemctl --user enable --now netanet`)",
                unit_path.display(),
                desktop_path.display()
            ))
        }
    }
}

#[cfg(target_os = "linux")]
fn disable_linux() -> Result<String> {
    use std::fs;
    let mut removed = Vec::new();
    let is_root = unsafe { libc::geteuid() == 0 };

    if is_root {
        let _ = Command::new("systemctl")
            .args(["disable", "--now", "netanet.service"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        let sys_unit = std::path::Path::new("/etc/systemd/system/netanet.service");
        if sys_unit.exists() {
            let _ = fs::remove_file(sys_unit);
            let _ = Command::new("systemctl").args(["daemon-reload"]).status();
            removed.push(sys_unit.display().to_string());
        }
    }

    let _ = Command::new("systemctl")
        .args(["--user", "disable", "--now", "netanet.service"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();

    let cfg_dir = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from(".config"));
    for rel in ["systemd/user/netanet.service", "autostart/netanet.desktop"] {
        let p = cfg_dir.join(rel);
        if p.exists() {
            let _ = fs::remove_file(&p);
            removed.push(p.display().to_string());
        }
    }

    if removed.is_empty() {
        Ok("Autostart was not enabled.".to_string())
    } else {
        Ok(format!("Autostart disabled (removed: {}).", removed.join(", ")))
    }
}

#[cfg(target_os = "linux")]
fn status_linux() -> AutostartStatus {
    let sys_unit = std::path::Path::new("/etc/systemd/system/netanet.service");
    if sys_unit.exists() {
        return AutostartStatus {
            enabled: true,
            mechanism: "systemd-system".to_string(),
            detail: sys_unit.display().to_string(),
        };
    }

    let cfg_dir = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from(".config"));
    let user_unit = cfg_dir.join("systemd/user/netanet.service");
    if user_unit.exists() {
        return AutostartStatus {
            enabled: true,
            mechanism: "systemd-user".to_string(),
            detail: user_unit.display().to_string(),
        };
    }

    let desktop = cfg_dir.join("autostart/netanet.desktop");
    if desktop.exists() {
        return AutostartStatus {
            enabled: true,
            mechanism: "xdg-autostart".to_string(),
            detail: desktop.display().to_string(),
        };
    }

    AutostartStatus {
        enabled: false,
        mechanism: "none".to_string(),
        detail: String::new(),
    }
}
