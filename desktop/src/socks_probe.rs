use regex::Regex;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

static IP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""IP"\s*:\s*"([0-9A-Fa-f:.]{3,45})""#).unwrap());
static HTTP_OK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^HTTP/1\.[01] [23]\d\d").unwrap());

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
pub struct SocksCheckResult {
    pub ok: bool,
    pub exit_ip: Option<String>,
    pub latency_ms: Option<u64>,
    #[allow(dead_code)]
    pub endpoint: Option<String>,
    pub error: Option<String>,
}

/// Verifies end-to-end encrypted traffic through Tor's local SOCKS5 listener using
/// ATYP=DOMAIN (0x03) + verified TLS (system/webpki roots, SNI, hostname check).
pub async fn verify(socks_port: u16, timeout_ms: u64) -> SocksCheckResult {
    if socks_port == 0 {
        return SocksCheckResult {
            ok: false,
            exit_ip: None,
            latency_ms: None,
            endpoint: None,
            error: Some("SOCKS5 port unavailable".to_string()),
        };
    }

    let timeout = Duration::from_millis(timeout_ms);
    let primary = probe_domain_https(socks_port, "check.torproject.org", 443, "/api/ip", timeout).await;
    if primary.ok {
        return primary;
    }

    let fallback =
        probe_domain_https(socks_port, "cp.cloudflare.com", 443, "/generate_204", timeout).await;
    if fallback.ok {
        return fallback;
    }

    SocksCheckResult {
        ok: false,
        exit_ip: None,
        latency_ms: None,
        endpoint: None,
        error: primary
            .error
            .or(fallback.error)
            .or_else(|| Some("No response over SOCKS5".to_string())),
    }
}

async fn probe_domain_https(
    socks_port: u16,
    host: &str,
    port: u16,
    path: &str,
    timeout: Duration,
) -> SocksCheckResult {
    let start = Instant::now();
    let res = tokio::time::timeout(timeout, async {
        let mut raw = TcpStream::connect(("127.0.0.1", socks_port))
            .await
            .map_err(|e| format!("socks connect: {e}"))?;

        // 1. SOCKS5 greeting (NO AUTH)
        raw.write_all(&[0x05, 0x01, 0x00])
            .await
            .map_err(|e| format!("greeting write: {e}"))?;
        let mut greeting = [0u8; 2];
        raw.read_exact(&mut greeting)
            .await
            .map_err(|e| format!("greeting read: {e}"))?;
        if greeting[0] != 0x05 || greeting[1] != 0x00 {
            return Err("SOCKS5 auth rejected".to_string());
        }

        // 2. SOCKS5 CONNECT with ATYP=DOMAIN (0x03) for remote DNS resolution
        let host_bytes = host.as_bytes();
        if host_bytes.len() > 255 {
            return Err("domain too long".to_string());
        }
        let mut req = Vec::with_capacity(4 + 1 + host_bytes.len() + 2);
        req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
        req.extend_from_slice(host_bytes);
        req.extend_from_slice(&port.to_be_bytes());
        raw.write_all(&req)
            .await
            .map_err(|e| format!("connect write: {e}"))?;

        // 3. SOCKS5 reply
        let mut rep_hdr = [0u8; 4];
        raw.read_exact(&mut rep_hdr)
            .await
            .map_err(|e| format!("reply read: {e}"))?;
        if rep_hdr[1] != 0x00 {
            return Err(format!("SOCKS5 error 0x{:02x}", rep_hdr[1]));
        }
        match rep_hdr[3] {
            0x01 => {
                let mut skip = [0u8; 6];
                raw.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
            }
            0x03 => {
                let mut len = [0u8; 1];
                raw.read_exact(&mut len).await.map_err(|e| e.to_string())?;
                let mut skip = vec![0u8; len[0] as usize + 2];
                raw.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
            }
            0x04 => {
                let mut skip = [0u8; 18];
                raw.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
            }
            _ => return Err("SOCKS5 unknown ATYP".to_string()),
        }

        // 4. Upgrade to verified TLS with SNI
        let server_name =
            ServerName::try_from(host.to_string()).map_err(|_| "invalid SNI".to_string())?;
        let connector = TlsConnector::from(Arc::clone(&TLS_CONFIG));
        let mut tls = connector
            .connect(server_name, raw)
            .await
            .map_err(|e| format!("TLS error: {e}"))?;

        let http_req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Netanet/{}\r\nConnection: close\r\n\r\n",
            env!("CARGO_PKG_VERSION")
        );
        tls.write_all(http_req.as_bytes())
            .await
            .map_err(|e| format!("http write: {e}"))?;
        tls.flush().await.map_err(|e| format!("http flush: {e}"))?;

        let mut buf = vec![0u8; 2048];
        let mut total = 0usize;
        while total < buf.len() {
            let n = tls
                .read(&mut buf[total..])
                .await
                .map_err(|e| format!("http read: {e}"))?;
            if n == 0 {
                break;
            }
            total += n;
            if total > 120 {
                let s = String::from_utf8_lossy(&buf[..total]);
                if s.contains("\"IP\"") || s.contains("204 No Content") {
                    break;
                }
            }
        }

        let response = String::from_utf8_lossy(&buf[..total]).into_owned();
        if HTTP_OK_RE.is_match(&response) {
            let exit_ip = IP_RE.captures(&response).map(|c| c[1].to_string());
            Ok(exit_ip)
        } else {
            Err(format!("Unexpected HTTPS response from {host}"))
        }
    })
    .await;

    let elapsed = start.elapsed().as_millis().max(1) as u64;
    match res {
        Ok(Ok(exit_ip)) => SocksCheckResult {
            ok: true,
            exit_ip,
            latency_ms: Some(elapsed),
            endpoint: Some(host.to_string()),
            error: None,
        },
        Ok(Err(err)) => SocksCheckResult {
            ok: false,
            exit_ip: None,
            latency_ms: None,
            endpoint: Some(host.to_string()),
            error: Some(err.chars().take(64).collect()),
        },
        Err(_) => SocksCheckResult {
            ok: false,
            exit_ip: None,
            latency_ms: None,
            endpoint: Some(host.to_string()),
            error: Some("timeout".to_string()),
        },
    }
}
