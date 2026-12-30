use crate::paths::{AppPaths, write_private_file};
use anyhow::{Result, bail};
use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use std::fs;
use std::str::FromStr;

pub const DEFAULT_WEBTUNNEL_URL: &str =
    "https://raw.githack.com/igareck/vpn-configs-for-russia/main/TOR-BRIDGES/TOR_BRIDGES_WEBTUNNEL.txt";
pub const DEFAULT_TOP100_URL: &str =
    "https://raw.githubusercontent.com/igareck/vpn-configs-for-russia/main/TOR-BRIDGES/TOR_BRIDGES_TOP100.txt";
pub const DEFAULT_BACKUP_WEBTUNNEL_URL: &str =
    "https://raw.githubusercontent.com/scriptzteam/Tor-Bridges-Collector-v2/refs/heads/main/bridges/webtunnel_tested.txt";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language_code: String,
    pub webtunnel_url: String,
    pub top100_url: String,
    pub backup_webtunnel_url: String,
    pub socks_port: u16,
    pub socks_only: bool,
    pub ipv6_enabled: bool,
    pub auto_refresh_on_connect: bool,
    pub tor_attempt_timeout_sec: u64,
    pub probe_timeout_ms: u64,
    pub bypass_cidrs: Vec<String>,
    pub tor_path: Option<String>,
    pub pt_path: Option<String>,
    pub wintun_path: Option<String>,
    pub dns_mode: DnsMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsMode {
    Virtual,
    OverTcp,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language_code: detect_system_lang(),
            webtunnel_url: DEFAULT_WEBTUNNEL_URL.to_string(),
            top100_url: DEFAULT_TOP100_URL.to_string(),
            backup_webtunnel_url: DEFAULT_BACKUP_WEBTUNNEL_URL.to_string(),
            socks_port: 9050,
            socks_only: false,
            ipv6_enabled: false,
            auto_refresh_on_connect: true,
            tor_attempt_timeout_sec: 45,
            probe_timeout_ms: 3800,
            bypass_cidrs: Vec::new(),
            tor_path: None,
            pt_path: None,
            wintun_path: None,
            dns_mode: DnsMode::Virtual,
        }
    }
}

impl AppConfig {
    pub fn load(paths: &AppPaths) -> Self {
        let Ok(raw) = fs::read_to_string(&paths.settings_file) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&raw).unwrap_or_default();
        cfg.sanitize();
        cfg
    }

    pub fn save(&mut self, paths: &AppPaths) -> Result<()> {
        self.sanitize();
        let json = serde_json::to_string_pretty(self)?;
        write_private_file(&paths.settings_file, json.as_bytes())
    }

    pub fn sanitize(&mut self) {
        if !self.webtunnel_url.starts_with("https://") {
            self.webtunnel_url = DEFAULT_WEBTUNNEL_URL.to_string();
        }
        if !self.top100_url.starts_with("https://") {
            self.top100_url = DEFAULT_TOP100_URL.to_string();
        }
        if !self.backup_webtunnel_url.starts_with("https://") {
            self.backup_webtunnel_url = DEFAULT_BACKUP_WEBTUNNEL_URL.to_string();
        }
        if self.socks_port == 0 {
            self.socks_port = 9050;
        }
        self.tor_attempt_timeout_sec = self.tor_attempt_timeout_sec.clamp(15, 120);
        self.probe_timeout_ms = self.probe_timeout_ms.clamp(1000, 15_000);
        self.language_code = self.language_code.trim().to_lowercase();
        if self.language_code.is_empty() {
            self.language_code = "en".to_string();
        }
        self.bypass_cidrs
            .retain(|c| IpNet::from_str(c.trim()).is_ok() || c.trim().parse::<std::net::IpAddr>().is_ok());
    }

    pub fn set_kv(&mut self, key: &str, value: &str) -> Result<()> {
        let v = value.trim();
        match key.trim().to_lowercase().as_str() {
            "lang" | "language" | "language_code" => {
                if v.is_empty() || v.len() > 8 || !v.chars().all(|c| c.is_ascii_alphabetic() || c == '-' || c == '_') {
                    bail!("Invalid language code: {v}");
                }
                self.language_code = v.to_lowercase();
            }
            "webtunnel_url" => {
                ensure_https(v)?;
                self.webtunnel_url = v.to_string();
            }
            "top100_url" => {
                ensure_https(v)?;
                self.top100_url = v.to_string();
            }
            "backup_webtunnel_url" => {
                ensure_https(v)?;
                self.backup_webtunnel_url = v.to_string();
            }
            "socks_port" => {
                let p: u16 = v.parse()?;
                if p == 0 {
                    bail!("socks_port must be 1..65535");
                }
                self.socks_port = p;
            }
            "socks_only" => self.socks_only = parse_bool(v)?,
            "ipv6" | "ipv6_enabled" => self.ipv6_enabled = parse_bool(v)?,
            "auto_refresh" | "auto_refresh_on_connect" => {
                self.auto_refresh_on_connect = parse_bool(v)?;
            }
            "tor_timeout" | "tor_attempt_timeout_sec" => {
                let s: u64 = v.parse()?;
                self.tor_attempt_timeout_sec = s.clamp(15, 120);
            }
            "probe_timeout" | "probe_timeout_ms" => {
                let ms: u64 = v.parse()?;
                self.probe_timeout_ms = ms.clamp(1000, 15_000);
            }
            "bypass" | "bypass_cidrs" => {
                if v.is_empty() {
                    self.bypass_cidrs.clear();
                } else {
                    let mut parsed = Vec::new();
                    for item in v.split(',') {
                        let s = item.trim();
                        if s.is_empty() {
                            continue;
                        }
                        if IpNet::from_str(s).is_err() && s.parse::<std::net::IpAddr>().is_err() {
                            bail!("Invalid IP/CIDR: {s}");
                        }
                        parsed.push(s.to_string());
                    }
                    self.bypass_cidrs = parsed;
                }
            }
            "tor_path" => {
                self.tor_path = if v.is_empty() { None } else { Some(v.to_string()) };
            }
            "pt_path" => {
                self.pt_path = if v.is_empty() { None } else { Some(v.to_string()) };
            }
            "wintun_path" => {
                self.wintun_path = if v.is_empty() { None } else { Some(v.to_string()) };
            }
            "dns_mode" => match v.to_lowercase().as_str() {
                "virtual" => self.dns_mode = DnsMode::Virtual,
                "over_tcp" | "over-tcp" => self.dns_mode = DnsMode::OverTcp,
                _ => bail!("dns_mode must be 'virtual' or 'over_tcp'"),
            },
            other => bail!("Unknown config key: {other}"),
        }
        Ok(())
    }
}

fn ensure_https(url: &str) -> Result<()> {
    if !url.starts_with("https://") {
        bail!("Only https:// URLs are permitted");
    }
    let parsed = url::Url::parse(url)?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        bail!("Invalid HTTPS URL: {url}");
    }
    Ok(())
}

fn parse_bool(s: &str) -> Result<bool> {
    match s.to_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => bail!("Expected boolean (true/false), got '{s}'"),
    }
}

fn detect_system_lang() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let code = val
                .split(['.', '_', '-', '@'])
                .next()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if !code.is_empty() && code != "c" && code != "posix" {
                return code;
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        if let Ok(out) = std::process::Command::new("powershell")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-NoProfile", "-Command", "(Get-Culture).TwoLetterISOLanguageName"])
            .output()
        {
            let code = String::from_utf8_lossy(&out.stdout).trim().to_lowercase();
            if code.len() == 2 && code.chars().all(|c| c.is_ascii_alphabetic()) {
                return code;
            }
        }
    }
    "en".to_string()
}
