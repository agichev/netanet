use crate::config::AppConfig;
use crate::model::{Bridge, BridgeListsMeta, BridgeSource, now_epoch_ms};
use crate::parser;
use crate::paths::{AppPaths, write_private_file};
use anyhow::{Result, bail};
use futures::StreamExt;
use regex::Regex;
use reqwest::header::{ACCEPT, CACHE_CONTROL, LOCATION, USER_AGENT};
use reqwest::{Client, redirect::Policy};
use std::collections::HashSet;
use std::fs;
use std::sync::LazyLock;
use std::time::Duration;
use url::Url;

const MAX_REDIRECTS: usize = 5;
const MAX_RESPONSE_BYTES: usize = 512 * 1024;
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

static GITHUB_BLOB_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^https://github\.com/([^/]+)/([^/]+)/blob/([^/]+)/(.+)$").unwrap());

#[derive(Debug, Clone)]
pub struct BridgeLoadResult {
    pub bridges: Vec<Bridge>,
    pub meta: BridgeListsMeta,
    pub warnings: Vec<String>,
}

struct MirrorEndpoint {
    label: &'static str,
    url: String,
}

pub struct BridgeRepository {
    paths: AppPaths,
    client: Client,
}

impl BridgeRepository {
    pub fn new(paths: AppPaths) -> Result<Self> {
        let client = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(9))
            .timeout(Duration::from_secs(16))
            .use_rustls_tls()
            .build()?;
        Ok(Self { paths, client })
    }

    pub fn load_cached(&self) -> BridgeLoadResult {
        let wt_text = fs::read_to_string(self.paths.webtunnel_cache()).unwrap_or_default();
        let top_text = fs::read_to_string(self.paths.top100_cache()).unwrap_or_default();
        let backup_text =
            fs::read_to_string(self.paths.webtunnel_backup_cache()).unwrap_or_default();

        let wt = parser::parse_list(&wt_text, BridgeSource::WebTunnelList, 0);
        let top = parser::parse_list(&top_text, BridgeSource::Top100List, wt.len());
        let backup = parser::parse_list(
            &backup_text,
            BridgeSource::WebTunnelBackup,
            wt.len() + top.len(),
        );

        let last_updated_epoch_ms = fs::read_to_string(self.paths.cache_meta_file())
            .ok()
            .and_then(|s| serde_json::from_str::<BridgeListsMeta>(&s).ok())
            .and_then(|m| m.last_updated_epoch_ms);

        let mut bridges = Vec::with_capacity(wt.len() + top.len() + backup.len());
        bridges.extend(wt.clone());
        bridges.extend(backup.clone());
        bridges.extend(top.clone());

        BridgeLoadResult {
            bridges,
            meta: BridgeListsMeta {
                webtunnel_count: wt.len(),
                top100_count: top.len(),
                webtunnel_backup_count: backup.len(),
                last_updated_epoch_ms,
                used_cache: true,
            },
            warnings: Vec::new(),
        }
    }

    pub async fn fetch_latest<F>(&self, cfg: &AppConfig, mut on_log: F) -> BridgeLoadResult
    where
        F: FnMut(String),
    {
        let mut warnings = Vec::new();
        let mut used_cache = false;
        let lang = cfg.language_code.to_lowercase();

        let wt_candidates = build_mirrors(
            &cfg.webtunnel_url,
            "igareck/vpn-configs-for-russia/main/TOR-BRIDGES/TOR_BRIDGES_WEBTUNNEL.txt",
            "igareck/vpn-configs-for-russia@main/TOR-BRIDGES/TOR_BRIDGES_WEBTUNNEL.txt",
            &lang,
        );
        let top_candidates = build_mirrors(
            &cfg.top100_url,
            "igareck/vpn-configs-for-russia/main/TOR-BRIDGES/TOR_BRIDGES_TOP100.txt",
            "igareck/vpn-configs-for-russia@main/TOR-BRIDGES/TOR_BRIDGES_TOP100.txt",
            &lang,
        );
        let backup_candidates = build_mirrors(
            &cfg.backup_webtunnel_url,
            "scriptzteam/Tor-Bridges-Collector-v2/main/bridges/webtunnel_tested.txt",
            "scriptzteam/Tor-Bridges-Collector-v2@main/bridges/webtunnel_tested.txt",
            &lang,
        );

        on_log("Fetching primary WebTunnel list...".to_string());
        let wt_parsed = self
            .fetch_first_working(&wt_candidates, BridgeSource::WebTunnelList, 0, &mut on_log)
            .await;
        let wt_bridges = match wt_parsed {
            Some(ref list) if !list.is_empty() => {
                let raw = list
                    .iter()
                    .map(|b| b.raw_line.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let _ = write_private_file(&self.paths.webtunnel_cache(), raw.as_bytes());
                list.clone()
            }
            _ => {
                used_cache = true;
                warnings.push("Primary WebTunnel fetch failed, using cached list".to_string());
                let cached = fs::read_to_string(self.paths.webtunnel_cache()).unwrap_or_default();
                parser::parse_list(&cached, BridgeSource::WebTunnelList, 0)
            }
        };

        on_log("Fetching Top 100 list...".to_string());
        let top_parsed = self
            .fetch_first_working(
                &top_candidates,
                BridgeSource::Top100List,
                wt_bridges.len(),
                &mut on_log,
            )
            .await;
        let top_bridges = match top_parsed {
            Some(ref list) if !list.is_empty() => {
                let raw = list
                    .iter()
                    .map(|b| b.raw_line.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let _ = write_private_file(&self.paths.top100_cache(), raw.as_bytes());
                list.clone()
            }
            _ => {
                used_cache = true;
                warnings.push("Top 100 fetch failed, using cached list".to_string());
                let cached = fs::read_to_string(self.paths.top100_cache()).unwrap_or_default();
                parser::parse_list(&cached, BridgeSource::Top100List, wt_bridges.len())
            }
        };

        on_log("Fetching backup WebTunnel mirror...".to_string());
        let backup_offset = wt_bridges.len() + top_bridges.len();
        let backup_parsed = self
            .fetch_first_working(
                &backup_candidates,
                BridgeSource::WebTunnelBackup,
                backup_offset,
                &mut on_log,
            )
            .await;
        let backup_bridges = match backup_parsed {
            Some(ref list) if !list.is_empty() => {
                let raw = list
                    .iter()
                    .map(|b| b.raw_line.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let _ = write_private_file(&self.paths.webtunnel_backup_cache(), raw.as_bytes());
                list.clone()
            }
            _ => {
                used_cache = true;
                warnings.push("Backup WebTunnel fetch failed, using cached list".to_string());
                let cached =
                    fs::read_to_string(self.paths.webtunnel_backup_cache()).unwrap_or_default();
                parser::parse_list(&cached, BridgeSource::WebTunnelBackup, backup_offset)
            }
        };

        let any_fresh = wt_parsed.is_some() || top_parsed.is_some() || backup_parsed.is_some();
        let last_updated_epoch_ms = if any_fresh {
            Some(now_epoch_ms())
        } else {
            fs::read_to_string(self.paths.cache_meta_file())
                .ok()
                .and_then(|s| serde_json::from_str::<BridgeListsMeta>(&s).ok())
                .and_then(|m| m.last_updated_epoch_ms)
        };

        let meta = BridgeListsMeta {
            webtunnel_count: wt_bridges.len(),
            top100_count: top_bridges.len(),
            webtunnel_backup_count: backup_bridges.len(),
            last_updated_epoch_ms,
            used_cache,
        };
        if any_fresh
            && let Ok(json) = serde_json::to_string_pretty(&meta)
        {
            let _ = write_private_file(&self.paths.cache_meta_file(), json.as_bytes());
        }

        on_log(format!(
            "Loaded bridges: wt={}, top100={}, backup_wt={}",
            wt_bridges.len(),
            top_bridges.len(),
            backup_bridges.len()
        ));

        let mut bridges = Vec::with_capacity(wt_bridges.len() + backup_bridges.len() + top_bridges.len());
        bridges.extend(wt_bridges);
        bridges.extend(backup_bridges);
        bridges.extend(top_bridges);

        BridgeLoadResult {
            bridges,
            meta,
            warnings,
        }
    }

    async fn fetch_first_working<F>(
        &self,
        mirrors: &[MirrorEndpoint],
        source: BridgeSource,
        start_order_index: usize,
        on_log: &mut F,
    ) -> Option<Vec<Bridge>>
    where
        F: FnMut(String),
    {
        for mirror in mirrors {
            match self.http_get_bounded(&mirror.url).await {
                Ok(body) if !body.trim().is_empty() => {
                    let parsed = parser::parse_list(&body, source, start_order_index);
                    if !parsed.is_empty() {
                        on_log(format!(
                            "Fetched {} entries via {}",
                            parsed.len(),
                            mirror.label
                        ));
                        return Some(parsed);
                    }
                    on_log(format!(
                        "No valid entries from {}, trying next mirror...",
                        mirror.label
                    ));
                }
                Ok(_) => {
                    on_log(format!("Empty response from {}", mirror.label));
                }
                Err(e) => {
                    on_log(format!("Mirror failed ({}): {e}", mirror.label));
                }
            }
        }
        None
    }

    async fn http_get_bounded(&self, initial_url: &str) -> Result<String> {
        let mut current = Url::parse(initial_url)?;
        for _ in 0..=MAX_REDIRECTS {
            if current.scheme() != "https" {
                bail!("Non-HTTPS URL blocked");
            }
            let host = current.host_str().unwrap_or("");
            if parser::is_private_or_loopback_host(host) {
                bail!("Private/loopback host blocked");
            }

            let resp = self
                .client
                .get(current.clone())
                .header(USER_AGENT, BROWSER_UA)
                .header(ACCEPT, "text/html,text/plain,*/*")
                .header(CACHE_CONTROL, "no-cache")
                .send()
                .await?;

            let status = resp.status();
            if status.is_redirection() {
                let loc = resp
                    .headers()
                    .get(LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| anyhow::anyhow!("Redirect without Location"))?;
                current = current.join(loc)?;
                continue;
            }
            if !status.is_success() {
                bail!("HTTP {}", status.as_u16());
            }

            let mut buf = Vec::with_capacity(16 * 1024);
            let mut stream = resp.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let bytes = chunk?;
                let remaining = MAX_RESPONSE_BYTES.saturating_sub(buf.len());
                if remaining == 0 {
                    break;
                }
                let take = bytes.len().min(remaining);
                buf.extend_from_slice(&bytes[..take]);
            }
            return Ok(String::from_utf8_lossy(&buf).into_owned());
        }
        bail!("Too many redirects")
    }
}

fn build_mirrors(
    user_url: &str,
    github_path: &str,
    jsdelivr_path: &str,
    lang_code: &str,
) -> Vec<MirrorEndpoint> {
    let raw_github = format!("https://raw.githubusercontent.com/{github_path}");
    let raw_githack = format!("https://raw.githack.com/{github_path}");
    let jsdelivr = format!("https://cdn.jsdelivr.net/gh/{jsdelivr_path}");
    let primary_raw = convert_github_blob_to_raw(user_url.trim());
    let primary_raw = if primary_raw.is_empty() {
        raw_github.clone()
    } else {
        primary_raw
    };

    let encoded_target = url::form_urlencoded::byte_serialize(raw_github.as_bytes()).collect::<String>();

    let direct_githack = MirrorEndpoint {
        label: "raw.githack.com",
        url: raw_githack,
    };
    let direct_raw = MirrorEndpoint {
        label: "raw.githubusercontent.com",
        url: primary_raw,
    };
    let cdn_jsdelivr = MirrorEndpoint {
        label: "cdn.jsdelivr.net",
        url: jsdelivr,
    };
    let yandex_ru = MirrorEndpoint {
        label: "translate.yandex.ru",
        url: format!("https://translate.yandex.ru/translate?url={encoded_target}&lang=de-de"),
    };
    let yandex_com = MirrorEndpoint {
        label: "translate.yandex.com",
        url: format!("https://translate.yandex.com/translate?url={encoded_target}&lang=de-de"),
    };
    let google_goog = MirrorEndpoint {
        label: "translate.goog",
        url: format!(
            "https://raw-githubusercontent-com.translate.goog/{github_path}?_x_tr_sl=auto&_x_tr_tl=en&_x_tr_hl=en"
        ),
    };
    let google_web = MirrorEndpoint {
        label: "translate.google.com",
        url: format!("https://translate.google.com/translate?sl=auto&tl=en&u={encoded_target}"),
    };

    let ordered = match lang_code {
        "ru" | "be" => vec![
            direct_githack,
            direct_raw,
            yandex_ru,
            yandex_com,
            cdn_jsdelivr,
            google_goog,
            google_web,
        ],
        "zh" => vec![
            cdn_jsdelivr,
            direct_githack,
            direct_raw,
            yandex_com,
            yandex_ru,
            google_goog,
            google_web,
        ],
        _ => vec![
            direct_githack,
            direct_raw,
            cdn_jsdelivr,
            google_goog,
            google_web,
            yandex_com,
            yandex_ru,
        ],
    };

    let mut seen = HashSet::new();
    ordered
        .into_iter()
        .filter(|m| seen.insert(m.url.clone()))
        .collect()
}

fn convert_github_blob_to_raw(url: &str) -> String {
    if let Some(caps) = GITHUB_BLOB_RE.captures(url) {
        format!(
            "https://raw.githubusercontent.com/{}/{}/{}/{}",
            &caps[1], &caps[2], &caps[3], &caps[4]
        )
    } else {
        url.to_string()
    }
}
