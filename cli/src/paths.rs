use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub engine_dir: PathBuf,
    pub tor_data_dir: PathBuf,
    pub pt_state_dir: PathBuf,
    pub settings_file: PathBuf,
    pub daemon_state_file: PathBuf,
    pub log_file: PathBuf,
    pub tun_lock_file: PathBuf,
    #[cfg(unix)]
    pub ipc_socket_file: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self> {
        let base = resolve_base_dir()?;
        let data_dir = base.clone();
        let cache_dir = base.join("bridge_cache");
        let engine_dir = base.join("engine");
        let tor_data_dir = base.join("tor_data");
        let pt_state_dir = base.join("pt_state");
        let settings_file = base.join("settings.json");
        let daemon_state_file = base.join("daemon.json");
        let log_file = base.join("netanet.log");
        let tun_lock_file = base.join("tun_active.lock");
        #[cfg(unix)]
        let ipc_socket_file = resolve_unix_socket_path(&base);

        let paths = Self {
            data_dir,
            cache_dir,
            engine_dir,
            tor_data_dir,
            pt_state_dir,
            settings_file,
            daemon_state_file,
            log_file,
            tun_lock_file,
            #[cfg(unix)]
            ipc_socket_file,
        };
        Ok(paths)
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.data_dir,
            &self.cache_dir,
            &self.engine_dir,
            &self.tor_data_dir,
            &self.pt_state_dir,
        ] {
            fs::create_dir_all(dir)
                .with_context(|| format!("Failed to create directory {}", dir.display()))?;
            set_owner_only_dir(dir);
        }
        Ok(())
    }

    pub fn webtunnel_cache(&self) -> PathBuf {
        self.cache_dir.join("webtunnel.txt")
    }

    pub fn top100_cache(&self) -> PathBuf {
        self.cache_dir.join("top100.txt")
    }

    pub fn webtunnel_backup_cache(&self) -> PathBuf {
        self.cache_dir.join("webtunnel_backup.txt")
    }

    pub fn cache_meta_file(&self) -> PathBuf {
        self.cache_dir.join("meta.json")
    }

    pub fn torrc_file(&self) -> PathBuf {
        self.tor_data_dir.join("torrc")
    }

    pub fn control_port_file(&self) -> PathBuf {
        self.tor_data_dir.join("control_port")
    }

    pub fn control_cookie_file(&self) -> PathBuf {
        self.tor_data_dir.join("control_auth_cookie")
    }
}

fn resolve_base_dir() -> Result<PathBuf> {
    if let Ok(custom) = std::env::var("NETANET_HOME")
        && !custom.trim().is_empty()
    {
        return Ok(PathBuf::from(custom));
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(local) = dirs::data_local_dir() {
            return Ok(local.join("Netanet"));
        }
        if let Some(home) = dirs::home_dir() {
            return Ok(home.join(".netanet"));
        }
        Ok(PathBuf::from("C:\\ProgramData\\Netanet"))
    }

    #[cfg(target_os = "linux")]
    {
        // When running as root system service, store state under /var/lib/netanet
        let is_root = unsafe { libc::geteuid() == 0 };
        if is_root {
            return Ok(PathBuf::from("/var/lib/netanet"));
        }
        if let Some(cfg) = dirs::config_dir() {
            return Ok(cfg.join("netanet"));
        }
        if let Some(home) = dirs::home_dir() {
            return Ok(home.join(".config").join("netanet"));
        }
        Ok(PathBuf::from("/tmp/netanet"))
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
    {
        if let Some(cfg) = dirs::config_dir() {
            return Ok(cfg.join("netanet"));
        }
        Ok(PathBuf::from(".netanet"))
    }
}

#[cfg(unix)]
fn resolve_unix_socket_path(base: &Path) -> PathBuf {
    let is_root = unsafe { libc::geteuid() == 0 };
    if is_root && Path::new("/run").exists() {
        PathBuf::from("/run/netanet.sock")
    } else if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime.trim().is_empty()
        && Path::new(&runtime).exists()
    {
        PathBuf::from(runtime).join("netanet.sock")
    } else {
        base.join("netanet.sock")
    }
}

pub fn set_owner_only_file(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o600);
            let _ = fs::set_permissions(path, perms);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

pub fn set_owner_only_dir(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o700);
            let _ = fs::set_permissions(path, perms);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

pub fn write_private_file(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        f.write_all(content)?;
        set_owner_only_file(path);
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(path, content).with_context(|| format!("Failed to write {}", path.display()))?;
        Ok(())
    }
}
