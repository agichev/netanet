use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeType {
    WebTunnel,
    Obfs4,
    MeekLite,
    Snowflake,
    Vanilla,
}

impl BridgeType {
    pub fn label(self) -> &'static str {
        match self {
            Self::WebTunnel => "WebTunnel",
            Self::Obfs4 => "obfs4",
            Self::MeekLite => "meek_lite",
            Self::Snowflake => "Snowflake",
            Self::Vanilla => "Direct",
        }
    }

    pub fn tor_transport(self) -> Option<&'static str> {
        match self {
            Self::WebTunnel => Some("webtunnel"),
            Self::Obfs4 => Some("obfs4"),
            Self::MeekLite => Some("meek_lite"),
            Self::Snowflake => Some("snowflake"),
            Self::Vanilla => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeSource {
    WebTunnelList,
    Top100List,
    WebTunnelBackup,
}

impl BridgeSource {
    pub fn tag(self) -> &'static str {
        match self {
            Self::WebTunnelList => "WT",
            Self::Top100List => "TOP",
            Self::WebTunnelBackup => "BWT",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::WebTunnelList => "WEBTUNNEL_LIST",
            Self::Top100List => "TOP100_LIST",
            Self::WebTunnelBackup => "WEBTUNNEL_BACKUP",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeStatus {
    Unknown,
    Reachable,
    Active,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bridge {
    pub id: String,
    pub raw_line: String,
    pub bridge_type: BridgeType,
    pub source: BridgeSource,
    pub order_index: usize,
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
    pub url: Option<String>,
    pub probe_host: String,
    pub probe_port: u16,
    pub latency_ms: Option<u64>,
    pub status: BridgeStatus,
}

impl Bridge {
    pub fn display_endpoint(&self) -> String {
        if self.bridge_type == BridgeType::WebTunnel
            && let Some(ref u) = self.url
        {
            return u
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_string();
        }
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BridgeListsMeta {
    pub webtunnel_count: usize,
    pub top100_count: usize,
    pub webtunnel_backup_count: usize,
    pub last_updated_epoch_ms: Option<u64>,
    pub used_cache: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VpnPhase {
    Disconnected,
    FetchingBridges,
    TestingWebTunnel,
    TestingTop100,
    StartingTor,
    EstablishingTunnel,
    Connected,
    Stopping,
    Error,
}

impl VpnPhase {
    pub fn is_busy(self) -> bool {
        matches!(
            self,
            Self::FetchingBridges
                | Self::TestingWebTunnel
                | Self::TestingTop100
                | Self::StartingTor
                | Self::EstablishingTunnel
                | Self::Stopping
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::FetchingBridges => "Fetching bridges",
            Self::TestingWebTunnel => "Probing WebTunnel",
            Self::TestingTop100 => "Probing Top 100",
            Self::StartingTor => "Connecting",
            Self::EstablishingTunnel => "Starting TUN",
            Self::Connected => "Connected",
            Self::Stopping => "Disconnecting",
            Self::Error => "Error",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrafficStats {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_speed_bps: u64,
    pub tx_speed_bps: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VpnState {
    pub phase: VpnPhase,
    pub mode: String, // "tun" or "socks-only"
    pub progress_percent: u8,
    pub tor_bootstrap_percent: u8,
    pub active_bridge: Option<Bridge>,
    pub testing_endpoint: Option<String>,
    pub socks_port: Option<u16>,
    pub exit_ip: Option<String>,
    pub connected_since_epoch_ms: Option<u64>,
    pub traffic: TrafficStats,
    pub lists_meta: BridgeListsMeta,
    pub error_message: Option<String>,
}

impl Default for VpnState {
    fn default() -> Self {
        Self {
            phase: VpnPhase::Disconnected,
            mode: "tun".to_string(),
            progress_percent: 0,
            tor_bootstrap_percent: 0,
            active_bridge: None,
            testing_endpoint: None,
            socks_port: None,
            exit_ip: None,
            connected_since_epoch_ms: None,
            traffic: TrafficStats::default(),
            lists_meta: BridgeListsMeta::default(),
            error_message: None,
        }
    }
}

pub fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
