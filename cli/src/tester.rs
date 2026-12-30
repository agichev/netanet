use crate::model::{Bridge, BridgeType};
use crate::parser;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio_rustls::TlsConnector;

static TLS_CONFIG: LazyLock<Arc<ClientConfig>> = LazyLock::new(|| {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    Arc::new(
        ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
});

#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub bridge_id: String,
    pub reachable: bool,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
}

pub async fn probe_bridge(bridge: &Bridge, timeout_ms: u64) -> ProbeResult {
    if parser::is_private_or_loopback_host(&bridge.probe_host) {
        return ProbeResult {
            bridge_id: bridge.id.clone(),
            reachable: false,
            latency_ms: None,
            error: Some("blocked host".to_string()),
        };
    }

    match bridge.bridge_type {
        BridgeType::WebTunnel => probe_webtunnel(bridge, timeout_ms).await,
        BridgeType::MeekLite | BridgeType::Snowflake => ProbeResult {
            bridge_id: bridge.id.clone(),
            reachable: true,
            latency_ms: None,
            error: None,
        },
        BridgeType::Obfs4 | BridgeType::Vanilla => probe_tcp(bridge, timeout_ms).await,
    }
}

async fn connect_public_tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let addrs = tokio::time::timeout(timeout, tokio::net::lookup_host((host, port)))
        .await
        .map_err(|_| "dns timeout".to_string())?
        .map_err(|_| "dns error".to_string())?;

    let mut last_err = "no address".to_string();
    for addr in addrs {
        if parser::is_private_or_loopback_ip(addr.ip()) {
            last_err = "blocked private ip".to_string();
            continue;
        }
        match tokio::time::timeout(timeout, TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(e)) => last_err = concise_io_error(&e),
            Err(_) => last_err = "timeout".to_string(),
        }
    }
    Err(last_err)
}

async fn probe_tcp(bridge: &Bridge, timeout_ms: u64) -> ProbeResult {
    let start = Instant::now();
    let timeout = Duration::from_millis(timeout_ms);
    match connect_public_tcp(&bridge.probe_host, bridge.probe_port, timeout).await {
        Ok(_stream) => ProbeResult {
            bridge_id: bridge.id.clone(),
            reachable: true,
            latency_ms: Some(start.elapsed().as_millis().max(1) as u64),
            error: None,
        },
        Err(err) => ProbeResult {
            bridge_id: bridge.id.clone(),
            reachable: false,
            latency_ms: None,
            error: Some(err),
        },
    }
}

async fn probe_webtunnel(bridge: &Bridge, timeout_ms: u64) -> ProbeResult {
    let start = Instant::now();
    let timeout = Duration::from_millis(timeout_ms);
    let tcp = match connect_public_tcp(&bridge.probe_host, bridge.probe_port, timeout).await {
        Ok(s) => s,
        Err(err) => {
            return ProbeResult {
                bridge_id: bridge.id.clone(),
                reachable: false,
                latency_ms: None,
                error: Some(err),
            };
        }
    };

    let server_name = match ServerName::try_from(bridge.probe_host.clone()) {
        Ok(n) => n,
        Err(_) => {
            return ProbeResult {
                bridge_id: bridge.id.clone(),
                reachable: false,
                latency_ms: None,
                error: Some("invalid sni".to_string()),
            };
        }
    };

    let connector = TlsConnector::from(Arc::clone(&TLS_CONFIG));
    match tokio::time::timeout(timeout, connector.connect(server_name, tcp)).await {
        Ok(Ok(_tls)) => ProbeResult {
            bridge_id: bridge.id.clone(),
            reachable: true,
            latency_ms: Some(start.elapsed().as_millis().max(1) as u64),
            error: None,
        },
        Ok(Err(_)) => ProbeResult {
            bridge_id: bridge.id.clone(),
            reachable: false,
            latency_ms: None,
            error: Some("tls/sni error".to_string()),
        },
        Err(_) => ProbeResult {
            bridge_id: bridge.id.clone(),
            reachable: false,
            latency_ms: None,
            error: Some("tls timeout".to_string()),
        },
    }
}

pub async fn probe_all<F>(
    bridges: &[Bridge],
    timeout_ms: u64,
    concurrency: usize,
    mut on_finished: F,
) -> Vec<ProbeResult>
where
    F: FnMut(&Bridge, &ProbeResult),
{
    let sem = Arc::new(Semaphore::new(concurrency.max(1)));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    for bridge in bridges.iter().cloned() {
        let sem = Arc::clone(&sem);
        let tx = tx.clone();
        tokio::spawn(async move {
            let permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let res = probe_bridge(&bridge, timeout_ms).await;
            drop(permit);
            let _ = tx.send((bridge, res));
        });
    }
    drop(tx);

    let mut out = Vec::with_capacity(bridges.len());
    while let Some((bridge, res)) = rx.recv().await {
        on_finished(&bridge, &res);
        out.push(res);
    }
    out
}

fn concise_io_error(e: &std::io::Error) -> String {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::ConnectionRefused => "refused".to_string(),
        ErrorKind::ConnectionReset => "reset".to_string(),
        ErrorKind::TimedOut => "timeout".to_string(),
        _ => {
            let s = e.to_string();
            s.chars().take(36).collect()
        }
    }
}
