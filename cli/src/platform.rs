use crate::model::Bridge;
use crate::parser;
use crate::paths::AppPaths;
use anyhow::Result;
use std::collections::HashSet;
use std::fs;
use std::net::IpAddr;
use std::process::Command;

pub fn is_elevated() -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        Command::new("net")
            .args(["session"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(target_os = "linux")]
    {
        if unsafe { libc::geteuid() == 0 } {
            return true;
        }
        // Check CAP_NET_ADMIN bit (bit 12 = 0x1000) in CapEff
        if let Ok(status) = fs::read_to_string("/proc/self/status") {
            for line in status.lines() {
                if let Some(hex_val) = line.strip_prefix("CapEff:")
                    && let Ok(mask) = u64::from_str_radix(hex_val.trim(), 16)
                {
                    return (mask & (1u64 << 12)) != 0;
                }
            }
        }
        false
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        false
    }
}

pub fn elevation_hint() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "Run terminal as Administrator for system TUN, or pass --socks-only."
    }
    #[cfg(target_os = "linux")]
    {
        "Run with sudo (or grant cap_net_admin+ep via setcap) for system TUN, or pass --socks-only."
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        "Elevated privileges required for system TUN, or pass --socks-only."
    }
}

/// Resolves the active bridge host and probeHost (for WebTunnel domains) to public IPs
/// before system TUN routes take effect, so Tor/lyrebird traffic never loops into the TUN.
pub async fn resolve_bridge_bypass_ips(bridge: &Bridge) -> Vec<IpAddr> {
    let mut hosts = Vec::new();
    hosts.push(bridge.host.clone());
    if !bridge.probe_host.eq_ignore_ascii_case(&bridge.host) {
        hosts.push(bridge.probe_host.clone());
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for host in hosts {
        if let Ok(ip) = host.parse::<IpAddr>() {
            if !parser::is_private_or_loopback_ip(ip) && seen.insert(ip) {
                out.push(ip);
            }
            continue;
        }
        if let Ok(Ok(addrs)) = tokio::time::timeout(
            std::time::Duration::from_secs(4),
            tokio::net::lookup_host((host.as_str(), bridge.probe_port)),
        )
        .await
        {
            for addr in addrs {
                let ip = addr.ip();
                if !parser::is_private_or_loopback_ip(ip) && seen.insert(ip) {
                    out.push(ip);
                }
            }
        }
    }
    out
}

pub fn recover_stale_state(paths: &AppPaths) -> Result<Vec<String>> {
    let mut actions = Vec::new();
    if paths.tun_lock_file.exists() {
        let content = fs::read_to_string(&paths.tun_lock_file).unwrap_or_default();
        actions.push(format!("Found stale TUN lock: {}", content.trim()));

        #[cfg(target_os = "linux")]
        {
            let _ = Command::new("ip")
                .args(["link", "delete", "netanet0"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            actions.push("Attempted removal of leftover interface netanet0".to_string());
        }
        #[cfg(target_os = "windows")]
        {
            actions.push(
                "Windows removes Wintun adapter automatically on process exit; if DNS looks stuck, run `ipconfig /flushdns` or reset adapter DNS to Automatic.".to_string(),
            );
        }

        let _ = fs::remove_file(&paths.tun_lock_file);
        actions.push("Removed stale tun_active.lock".to_string());
    }

    if paths.daemon_state_file.exists() {
        let _ = fs::remove_file(&paths.daemon_state_file);
        actions.push("Cleared stale daemon.json".to_string());
    }
    #[cfg(unix)]
    if paths.ipc_socket_file.exists() {
        let _ = fs::remove_file(&paths.ipc_socket_file);
        actions.push("Removed stale IPC socket".to_string());
    }

    if actions.is_empty() {
        actions.push("No stale TUN or daemon state found.".to_string());
    }
    Ok(actions)
}
