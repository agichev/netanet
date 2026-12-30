use crate::model::{Bridge, BridgeSource, BridgeStatus, BridgeType};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;
use url::Url;

static FINGERPRINT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9A-Fa-f]{40}$").unwrap());
static HOSTNAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9.-]{1,253}$").unwrap());
static SAFE_VER_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9.]{1,16}$").unwrap());
static SAFE_CERT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9+/=_-]{16,256}$").unwrap());
static SAFE_IAT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-2]$").unwrap());
static SAFE_PARAM_VALUE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._~:/?#\[\]@!$&'()*+,;=%-]{1,512}$").unwrap());
static CONTROL_CHARS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\x00-\x08\x0B-\x1F\x7F]").unwrap());
static HTML_SCRIPT_STYLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<(script|style)[^>]*>.*?</(?:script|style)>").unwrap());
static HTML_BREAK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>|</(?:p|div|li|tr|pre|h[1-6])>").unwrap());
static HTML_TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static NUMERIC_DEC_ENTITY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#(\d+);").unwrap());
static NUMERIC_HEX_ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&#[xX]([0-9A-Fa-f]+);").unwrap());
static URL_EQ_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\burl\s*=\s*").unwrap());
static VER_EQ_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bver\s*=\s*").unwrap());
static CERT_EQ_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bcert\s*=\s*").unwrap());
static IAT_EQ_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\biat-mode\s*=\s*").unwrap());

static WEBTUNNEL_INLINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"webtunnel\s+(\[[0-9A-Fa-f:]+\]:\d+|\d{1,3}(?:\.\d{1,3}){3}:\d+)\s+([0-9A-Fa-f]{40})\s+url=[^\s<>]+(?:\s+ver=[0-9.]+)?").unwrap()
});
static OBFS4_INLINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"obfs4\s+(\[[0-9A-Fa-f:]+\]:\d+|\d{1,3}(?:\.\d{1,3}){3}:\d+)\s+([0-9A-Fa-f]{40})\s+cert=[^\s<>]+(?:\s+iat-mode=\d+)?").unwrap()
});
static VANILLA_INLINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)(\d{1,3}(?:\.\d{1,3}){3}:\d+)\s+([0-9A-Fa-f]{40})").unwrap());

const FORBIDDEN_TORRC_CHARS: &[char] = &['\r', '\n', '\0', '"', '\'', '\\', ';'];

pub fn extract_clean_text(raw_body: &str) -> String {
    let sanitized = CONTROL_CHARS_RE.replace_all(raw_body, "");
    let prefix: String = sanitized.chars().take(1024).collect();
    let lower = prefix.to_lowercase();
    let looks_like_html = lower.contains("<!doctype")
        || lower.contains("<html")
        || lower.contains("<body")
        || lower.contains("<pre")
        || lower.contains("<br");

    if !looks_like_html {
        return sanitized.into_owned();
    }

    let text = HTML_SCRIPT_STYLE_RE.replace_all(&sanitized, "\n");
    let text = HTML_BREAK_RE.replace_all(&text, "\n");
    let text = HTML_TAG_RE.replace_all(&text, " ");
    let text = unescape_html_entities(&text);
    let text = CONTROL_CHARS_RE.replace_all(&text, "");
    let text = URL_EQ_RE.replace_all(&text, "url=");
    let text = VER_EQ_RE.replace_all(&text, "ver=");
    let text = CERT_EQ_RE.replace_all(&text, "cert=");
    let text = IAT_EQ_RE.replace_all(&text, "iat-mode=");
    text.into_owned()
}

pub fn parse_list(raw_text: &str, source: BridgeSource, start_order_index: usize) -> Vec<Bridge> {
    let clean_text = extract_clean_text(raw_text);
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let mut idx = start_order_index;

    for original_line in clean_text.lines() {
        let mut trimmed = original_line.trim();
        if let Some(rest) = trimmed.strip_prefix("Bridge ") {
            trimmed = rest.trim();
        } else if let Some(rest) = trimmed.strip_prefix("bridge ") {
            trimmed = rest.trim();
        }
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }
        if let Some(parsed) = parse_single(trimmed, source, idx)
            && seen.insert(parsed.raw_line.clone())
        {
            result.push(parsed);
            idx += 1;
        }
    }

    if result.is_empty() {
        let mut candidates = Vec::new();
        for m in WEBTUNNEL_INLINE_RE.find_iter(&clean_text) {
            candidates.push(m.as_str().trim().to_string());
        }
        for m in OBFS4_INLINE_RE.find_iter(&clean_text) {
            candidates.push(m.as_str().trim().to_string());
        }
        for caps in VANILLA_INLINE_RE.captures_iter(&clean_text) {
            let full = caps.get(0).map(|m| m.as_str().trim()).unwrap_or("");
            if !full.is_empty() {
                // Ensure not immediately preceded by webtunnel/obfs4 marker in the source
                if let Some(start) = caps.get(1).map(|m| m.start()) {
                    let before = &clean_text[start.saturating_sub(16)..start].to_lowercase();
                    if before.contains("webtunnel") || before.contains("obfs4") {
                        continue;
                    }
                }
                candidates.push(full.to_string());
            }
        }
        for candidate in candidates {
            if let Some(parsed) = parse_single(&candidate, source, idx)
                && seen.insert(parsed.raw_line.clone())
            {
                result.push(parsed);
                idx += 1;
            }
        }
    }

    result
}

fn parse_single(line: &str, source: BridgeSource, order_index: usize) -> Option<Bridge> {
    if line.len() > 1024 || line.chars().any(|c| FORBIDDEN_TORRC_CHARS.contains(&c)) {
        return None;
    }

    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 2 {
        return None;
    }

    let first_lower = tokens[0].to_lowercase();
    let (bridge_type, endpoint_token, fingerprint_token, param_start) = match first_lower.as_str() {
        "webtunnel" => {
            if tokens.len() < 3 {
                return None;
            }
            (BridgeType::WebTunnel, tokens[1], tokens[2], 3)
        }
        "obfs4" => {
            if tokens.len() < 3 {
                return None;
            }
            (BridgeType::Obfs4, tokens[1], tokens[2], 3)
        }
        "meek_lite" => {
            if tokens.len() < 3 {
                return None;
            }
            (BridgeType::MeekLite, tokens[1], tokens[2], 3)
        }
        "snowflake" => {
            if tokens.len() < 3 {
                return None;
            }
            (BridgeType::Snowflake, tokens[1], tokens[2], 3)
        }
        _ => {
            if !FINGERPRINT_RE.is_match(tokens[1]) {
                return None;
            }
            (BridgeType::Vanilla, tokens[0], tokens[1], 2)
        }
    };

    if !FINGERPRINT_RE.is_match(fingerprint_token) {
        return None;
    }

    let (host, port) = parse_host_port(endpoint_token)?;
    let is_ipv6 = host.contains(':');
    let normalized_endpoint = if is_ipv6 {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let fingerprint = fingerprint_token.to_uppercase();

    let mut safe_params = Vec::new();
    let mut validated_url: Option<String> = None;

    for token in &tokens[param_start..] {
        let Some(eq_idx) = token.find('=') else {
            continue;
        };
        if eq_idx == 0 {
            continue;
        }
        let key = token[..eq_idx].to_lowercase();
        let value = &token[eq_idx + 1..];

        match bridge_type {
            BridgeType::WebTunnel => match key.as_str() {
                "url" => {
                    if is_valid_https_url(value) {
                        validated_url = Some(value.to_string());
                        safe_params.push(format!("url={value}"));
                    } else {
                        return None;
                    }
                }
                "ver" => {
                    if SAFE_VER_RE.is_match(value) {
                        safe_params.push(format!("ver={value}"));
                    }
                }
                _ => {}
            },
            BridgeType::Obfs4 => match key.as_str() {
                "cert" => {
                    if SAFE_CERT_RE.is_match(value) {
                        safe_params.push(format!("cert={value}"));
                    }
                }
                "iat-mode" => {
                    if SAFE_IAT_RE.is_match(value) {
                        safe_params.push(format!("iat-mode={value}"));
                    }
                }
                _ => {}
            },
            BridgeType::MeekLite => match key.as_str() {
                "url" => {
                    if is_valid_https_url(value) {
                        validated_url = Some(value.to_string());
                        safe_params.push(format!("url={value}"));
                    }
                }
                "front" => {
                    if HOSTNAME_RE.is_match(value) {
                        safe_params.push(format!("front={value}"));
                    }
                }
                _ => {}
            },
            BridgeType::Snowflake => match key.as_str() {
                "url" => {
                    if is_valid_https_url(value) {
                        safe_params.push(format!("url={value}"));
                    }
                }
                "front" | "fronts" | "ice" | "fingerprint" | "utls-imitate" => {
                    if SAFE_PARAM_VALUE_RE.is_match(value) {
                        safe_params.push(format!("{key}={value}"));
                    }
                }
                _ => {}
            },
            BridgeType::Vanilla => {}
        }
    }

    if bridge_type == BridgeType::WebTunnel && validated_url.is_none() {
        return None;
    }
    if bridge_type == BridgeType::Obfs4 && !safe_params.iter().any(|p| p.starts_with("cert=")) {
        return None;
    }

    let mut rebuilt = String::new();
    if let Some(transport) = bridge_type.tor_transport() {
        rebuilt.push_str(transport);
        rebuilt.push(' ');
    }
    rebuilt.push_str(&normalized_endpoint);
    rebuilt.push(' ');
    rebuilt.push_str(&fingerprint);
    if !safe_params.is_empty() {
        rebuilt.push(' ');
        rebuilt.push_str(&safe_params.join(" "));
    }

    let mut probe_host = host.clone();
    let mut probe_port = port;
    if bridge_type == BridgeType::WebTunnel
        && let Some(ref u) = validated_url
    {
        let parsed_url = Url::parse(u).ok()?;
        if let Some(h) = parsed_url.host_str() {
            probe_host = h.trim_start_matches('[').trim_end_matches(']').to_string();
        }
        probe_port = parsed_url.port().unwrap_or(443);
    }

    Some(Bridge {
        id: sha256_short(&format!("{}:{}", source.name(), rebuilt)),
        raw_line: rebuilt,
        bridge_type,
        source,
        order_index,
        host,
        port,
        fingerprint,
        url: validated_url,
        probe_host,
        probe_port,
        latency_ms: None,
        status: BridgeStatus::Unknown,
    })
}

pub fn is_valid_https_url(value: &str) -> bool {
    if value.len() > 384 {
        return false;
    }
    let Ok(parsed) = Url::parse(value) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    !is_private_or_loopback_host(host) && parsed.port().is_none_or(|p| p > 0)
}

pub fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => is_private_v6(v6),
    }
}

fn is_private_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_unspecified()
        || v4.is_multicast()
        || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // Benchmarking / Virtual DNS pool
}

fn is_private_v6(v6: Ipv6Addr) -> bool {
    if let Some(mapped) = v6.to_ipv4_mapped() {
        return is_private_v4(mapped);
    }
    let seg0 = v6.segments()[0];
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || (seg0 & 0xfe00) == 0xfc00 // Unique local fc00::/7
        || (seg0 & 0xffc0) == 0xfe80 // Link-local fe80::/10
}

pub fn is_private_or_loopback_host(host: &str) -> bool {
    let h = host
        .trim()
        .to_lowercase()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if h.is_empty() || h == "localhost" || h.ends_with(".local") || h.ends_with(".internal") {
        return true;
    }
    if let Ok(ip) = h.parse::<IpAddr>() {
        return is_private_or_loopback_ip(ip);
    }
    false
}

fn parse_host_port(token: &str) -> Option<(String, u16)> {
    if let Some(rest) = token.strip_prefix('[') {
        let close = rest.find(']')?;
        let host = &rest[..close];
        let v6: Ipv6Addr = host.parse().ok()?;
        let port_str = rest[close + 1..].strip_prefix(':')?;
        let port: u16 = port_str.parse().ok()?;
        if port == 0 {
            return None;
        }
        Some((v6.to_string(), port))
    } else {
        let colon = token.rfind(':')?;
        let host = &token[..colon];
        if host.parse::<Ipv4Addr>().is_err() && !HOSTNAME_RE.is_match(host) {
            return None;
        }
        let port: u16 = token[colon + 1..].parse().ok()?;
        if port == 0 {
            return None;
        }
        Some((host.to_string(), port))
    }
}

fn unescape_html_entities(input: &str) -> String {
    let s = input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ");
    let s = NUMERIC_DEC_ENTITY.replace_all(&s, |caps: &regex::Captures| {
        if let Some(code) = caps[1].parse::<u32>().ok().filter(|c| (32..=126).contains(c)) {
            char::from_u32(code).map(|c| c.to_string()).unwrap_or_default()
        } else {
            String::new()
        }
    });
    let s = NUMERIC_HEX_ENTITY.replace_all(&s, |caps: &regex::Captures| {
        if let Some(code) = u32::from_str_radix(&caps[1], 16)
            .ok()
            .filter(|c| (32..=126).contains(c))
        {
            char::from_u32(code).map(|c| c.to_string()).unwrap_or_default()
        } else {
            String::new()
        }
    });
    s.into_owned()
}

fn sha256_short(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    hex::encode(&digest[..8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_webtunnel_and_obfs4() {
        let raw = r#"
        # comment
        webtunnel [2001:db8::1]:443 0123456789ABCDEF0123456789ABCDEF01234567 url=https://example.org/secret ver=0.0.1
        obfs4 198.51.100.10:443 ABCDEF0123456789ABCDEF0123456789ABCDEF01 cert=AAAAAAAAAAAAAAAAAAAAAA iat-mode=0
        "#;
        let bridges = parse_list(raw, BridgeSource::WebTunnelList, 0);
        assert_eq!(bridges.len(), 2);
        assert_eq!(bridges[0].bridge_type, BridgeType::WebTunnel);
        assert_eq!(bridges[0].probe_host, "example.org");
        assert_eq!(bridges[0].probe_port, 443);
        assert_eq!(bridges[1].bridge_type, BridgeType::Obfs4);
    }

    #[test]
    fn rejects_torrc_injection_and_ssrf_urls() {
        let raw = concat!(
            "webtunnel 203.0.113.5:443 0123456789ABCDEF0123456789ABCDEF01234567 url=https://example.org/a;ControlPort=0\n",
            "webtunnel 203.0.113.5:443 0123456789ABCDEF0123456789ABCDEF01234567 url=https://127.0.0.1/secret\n",
            "webtunnel 203.0.113.5:443 0123456789ABCDEF0123456789ABCDEF01234567 url=https://[::ffff:127.0.0.1]/secret\n",
            "webtunnel 203.0.113.5:443 0123456789ABCDEF0123456789ABCDEF01234567 url=http://example.org/insecure\n",
            "obfs4 203.0.113.5:443 0123456789ABCDEF0123456789ABCDEF01234567 cert=AAAAAAAAAAAAAAAAAAAAAA bad=injected\n",
        );
        let bridges = parse_list(raw, BridgeSource::WebTunnelList, 0);
        // Only the last obfs4 survives, and the unallowlisted bad=injected param is stripped!
        assert_eq!(bridges.len(), 1);
        assert!(!bridges[0].raw_line.contains("bad=injected"));
    }

    #[test]
    fn extracts_bridges_from_translated_html() {
        let html = r#"<!doctype html><html><body><script>var x=1;</script><pre>
        webtunnel [2001:db8::2]:443 0123456789ABCDEF0123456789ABCDEF01234567 url = https://wt.example.net/path ver = 0.0.2<br/>
        obfs4 198.51.100.22:8443 ABCDEF0123456789ABCDEF0123456789ABCDEF01 cert = BBBBBBBBBBBBBBBBBBBBBB iat-mode = 1
        </pre></body></html>"#;
        let bridges = parse_list(html, BridgeSource::WebTunnelList, 0);
        assert_eq!(bridges.len(), 2);
        assert!(bridges[0].raw_line.contains("url=https://wt.example.net/path"));
        assert!(bridges[0].raw_line.contains("ver=0.0.2"));
        assert!(bridges[1].raw_line.contains("iat-mode=1"));
    }

    #[test]
    fn blocks_private_and_mapped_hosts() {
        assert!(is_private_or_loopback_host("127.0.0.1"));
        assert!(is_private_or_loopback_host("localhost"));
        assert!(is_private_or_loopback_host("10.0.0.1"));
        assert!(is_private_or_loopback_host("192.168.1.1"));
        assert!(is_private_or_loopback_host("169.254.169.254"));
        assert!(is_private_or_loopback_host("::1"));
        assert!(is_private_or_loopback_host("::ffff:127.0.0.1"));
        assert!(is_private_or_loopback_host("198.18.0.1"));
        assert!(!is_private_or_loopback_host("example.org"));
        assert!(!is_private_or_loopback_host("203.0.113.42"));
    }
}
