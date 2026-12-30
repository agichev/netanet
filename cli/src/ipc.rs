use crate::model::VpnState;
use crate::paths::{AppPaths, write_private_file};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonInfo {
    pub pid: u32,
    #[cfg(not(unix))]
    pub port: u16,
    #[cfg(not(unix))]
    pub token: String,
    #[cfg(unix)]
    pub socket_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcRequest {
    #[cfg(not(unix))]
    pub token: String,
    pub cmd: String,
    pub lines: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Status { state: VpnState },
    Logs { lines: Vec<String> },
    Ok { message: String },
    Error { message: String },
}

pub fn load_daemon_info(paths: &AppPaths) -> Option<DaemonInfo> {
    let raw = fs::read_to_string(&paths.daemon_state_file).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn clear_daemon_info(paths: &AppPaths) {
    let _ = fs::remove_file(&paths.daemon_state_file);
    #[cfg(unix)]
    let _ = fs::remove_file(&paths.ipc_socket_file);
}

#[cfg(not(unix))]
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub async fn send_request(paths: &AppPaths, cmd: &str, lines: Option<usize>) -> Result<IpcResponse> {
    let info = load_daemon_info(paths).context("Netanet daemon is not running")?;

    #[cfg(unix)]
    {
        use tokio::net::UnixStream;
        let stream = UnixStream::connect(&info.socket_path)
            .await
            .context("Failed to connect to Netanet IPC socket")?;
        let (r, mut w) = stream.into_split();
        let req = IpcRequest {
            cmd: cmd.to_string(),
            lines,
        };
        let payload = serde_json::to_string(&req)? + "\n";
        w.write_all(payload.as_bytes()).await?;
        w.flush().await?;

        let mut reader = BufReader::new(r);
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        if line.is_empty() {
            bail!("Empty IPC reply");
        }
        Ok(serde_json::from_str(&line)?)
    }

    #[cfg(not(unix))]
    {
        use tokio::net::TcpStream;
        let stream = TcpStream::connect(("127.0.0.1", info.port))
            .await
            .context("Failed to connect to Netanet IPC port")?;
        let (r, mut w) = stream.into_split();
        let req = IpcRequest {
            token: info.token,
            cmd: cmd.to_string(),
            lines,
        };
        let payload = serde_json::to_string(&req)? + "\n";
        w.write_all(payload.as_bytes()).await?;
        w.flush().await?;

        let mut reader = BufReader::new(r);
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        if line.is_empty() {
            bail!("Empty IPC reply");
        }
        Ok(serde_json::from_str(&line)?)
    }
}

pub async fn spawn_ipc_server<H>(
    paths: AppPaths,
    shutdown: tokio_util::sync::CancellationToken,
    handler: H,
) -> Result<tokio::task::JoinHandle<()>>
where
    H: Fn(String, Option<usize>) -> IpcResponse + Send + Sync + 'static,
{
    let handler = std::sync::Arc::new(handler);

    #[cfg(unix)]
    {
        use crate::paths::set_owner_only_file;
        use tokio::net::UnixListener;

        let sock_path = paths.ipc_socket_file.clone();
        if sock_path.exists() {
            let _ = fs::remove_file(&sock_path);
        }
        let listener = UnixListener::bind(&sock_path)
            .with_context(|| format!("Failed to bind IPC socket {}", sock_path.display()))?;
        set_owner_only_file(&sock_path);

        let info = DaemonInfo {
            pid: std::process::id(),
            socket_path: sock_path.to_string_lossy().to_string(),
        };
        write_private_file(
            &paths.daemon_state_file,
            serde_json::to_string_pretty(&info)?.as_bytes(),
        )?;

        let handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { continue; };
                        let handler = std::sync::Arc::clone(&handler);
                        tokio::spawn(async move {
                            let (r, mut w) = stream.into_split();
                            let mut reader = BufReader::new(r);
                            let mut line = String::new();
                            if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                                return;
                            }
                            let resp = match serde_json::from_str::<IpcRequest>(&line) {
                                Ok(req) => handler(req.cmd, req.lines),
                                Err(_) => IpcResponse::Error { message: "Invalid IPC request".to_string() },
                            };
                            if let Ok(json) = serde_json::to_string(&resp) {
                                let _ = w.write_all(format!("{json}\n").as_bytes()).await;
                            }
                        });
                    }
                }
            }
            clear_daemon_info(&paths);
        });
        Ok(handle)
    }

    #[cfg(not(unix))]
    {
        use rand::RngCore;
        use tokio::net::TcpListener;

        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .context("Failed to bind loopback IPC port")?;
        let port = listener.local_addr()?.port();

        let mut token_bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut token_bytes);
        let token = hex::encode(token_bytes);

        let info = DaemonInfo {
            pid: std::process::id(),
            port,
            token: token.clone(),
        };
        write_private_file(
            &paths.daemon_state_file,
            serde_json::to_string_pretty(&info)?.as_bytes(),
        )?;

        let expected = std::sync::Arc::new(token);
        let handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { continue; };
                        let handler = std::sync::Arc::clone(&handler);
                        let expected = std::sync::Arc::clone(&expected);
                        tokio::spawn(async move {
                            let (r, mut w) = stream.into_split();
                            let mut reader = BufReader::new(r);
                            let mut line = String::new();
                            if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                                return;
                            }
                            let resp = match serde_json::from_str::<IpcRequest>(&line) {
                                Ok(req) if constant_time_eq(req.token.as_bytes(), expected.as_bytes()) => {
                                    handler(req.cmd, req.lines)
                                }
                                Ok(_) => IpcResponse::Error { message: "Unauthorized".to_string() },
                                Err(_) => IpcResponse::Error { message: "Invalid IPC request".to_string() },
                            };
                            if let Ok(json) = serde_json::to_string(&resp) {
                                let _ = w.write_all(format!("{json}\n").as_bytes()).await;
                            }
                        });
                    }
                }
            }
            clear_daemon_info(&paths);
        });
        Ok(handle)
    }
}
