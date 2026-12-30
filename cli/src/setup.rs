use crate::config::AppConfig;
use crate::paths::{AppPaths, set_owner_only_dir};
use anyhow::{Context, Result, bail};
use flate2::read::GzDecoder;
use futures::StreamExt;
use reqwest::{Client, redirect::Policy};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use tar::Archive;
use url::Url;

pub const TOR_BUNDLE_VERSION: &str = "16.0.4";
pub const WINTUN_VERSION: &str = "0.14.1";
pub const WINTUN_URL: &str = "https://www.wintun.net/builds/wintun-0.14.1.zip";
pub const WINTUN_SHA256: &str = "07c256185d6ee3652e09fa55c0b673e2624b565e02c4b9091c79ca7d2f24ef51";

#[derive(Debug, Clone)]
pub struct EngineBinaries {
    pub tor_exe: PathBuf,
    pub pt_exe: Option<PathBuf>,
    pub geoip: Option<PathBuf>,
    pub geoip6: Option<PathBuf>,
    pub wintun_dll: Option<PathBuf>,
}

struct TorBundleSpec {
    filename: &'static str,
    sha256: &'static str,
}

fn current_tor_bundle_spec() -> Result<TorBundleSpec> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    return Ok(TorBundleSpec {
        filename: "tor-expert-bundle-windows-x86_64-16.0.4.tar.gz",
        sha256: "a604c095282582fb7a466a47c945715f0ea148cbe8bbfe71a070970c702dbbd9",
    });

    #[cfg(all(target_os = "windows", target_arch = "x86"))]
    return Ok(TorBundleSpec {
        filename: "tor-expert-bundle-windows-i686-16.0.4.tar.gz",
        sha256: "321a3a27026edbf40d0576515ea0c133b9848e36dd0e4c0e3c318d1704ce9db9",
    });

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    return Ok(TorBundleSpec {
        filename: "tor-expert-bundle-linux-x86_64-16.0.4.tar.gz",
        sha256: "a5ac5838df392c793e98170ff86b4de01d85e9ac11a6471e5c8b6b60c83fc6c7",
    });

    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    return Ok(TorBundleSpec {
        filename: "tor-expert-bundle-linux-aarch64-16.0.4.tar.gz",
        sha256: "e0d3c391e5e94a9052e2a88c3d37548923b6f4a1b6011645d399a0ee7932ce98",
    });

    #[allow(unreachable_code)]
    Err(anyhow::anyhow!(
        "No preconfigured Tor Expert Bundle for this OS/architecture; specify --tor-path and --pt-path"
    ))
}

pub fn discover_binaries(paths: &AppPaths, cfg: &AppConfig) -> Option<EngineBinaries> {
    let tor_exe = find_tor(paths, cfg)?;
    let pt_exe = find_pt(paths, cfg, Some(&tor_exe));
    let (geoip, geoip6) = find_geoip(paths, &tor_exe);
    let wintun_dll = find_wintun(paths, cfg);
    Some(EngineBinaries {
        tor_exe,
        pt_exe,
        geoip,
        geoip6,
        wintun_dll,
    })
}

pub async fn ensure_ready<F>(
    paths: &AppPaths,
    cfg: &AppConfig,
    require_wintun: bool,
    force: bool,
    mut on_log: F,
) -> Result<EngineBinaries>
where
    F: FnMut(String),
{
    paths.ensure_dirs()?;

    if !force
        && let Some(bins) = discover_binaries(paths, cfg)
        && bins.pt_exe.is_some()
        && (!require_wintun || !cfg!(target_os = "windows") || bins.wintun_dll.is_some())
    {
        if cfg!(target_os = "windows")
            && require_wintun
            && let Some(ref w) = bins.wintun_dll
        {
            let _ = copy_wintun_beside_exe(w);
        }
        return Ok(bins);
    }

    if force || find_tor(paths, cfg).is_none() || find_pt(paths, cfg, find_tor(paths, cfg).as_deref()).is_none() {
        install_tor_bundle(paths, &mut on_log).await?;
    }

    #[cfg(target_os = "windows")]
    if require_wintun && (force || find_wintun(paths, cfg).is_none()) {
        install_wintun(paths, &mut on_log).await?;
    }

    let bins = discover_binaries(paths, cfg).context(
        "Tor binary still missing after setup. Install tor + lyrebird or pass --tor-path / --pt-path",
    )?;
    if let Some(ref w) = bins.wintun_dll {
        let _ = copy_wintun_beside_exe(w);
    }
    Ok(bins)
}

pub async fn install_tor_bundle<F>(paths: &AppPaths, on_log: &mut F) -> Result<()>
where
    F: FnMut(String),
{
    let spec = current_tor_bundle_spec()?;
    let urls = [
        format!(
            "https://dist.torproject.org/torbrowser/{TOR_BUNDLE_VERSION}/{}",
            spec.filename
        ),
        format!(
            "https://archive.torproject.org/tor-package-archive/torbrowser/{TOR_BUNDLE_VERSION}/{}",
            spec.filename
        ),
    ];

    on_log(format!(
        "Downloading Tor Expert Bundle {TOR_BUNDLE_VERSION} ({})...",
        spec.filename
    ));
    let data = download_verified(&urls, Some(spec.sha256), 120 * 1024 * 1024, on_log).await?;

    let target_dir = paths.engine_dir.join("tor-bundle");
    if target_dir.exists() {
        let _ = fs::remove_dir_all(&target_dir);
    }
    fs::create_dir_all(&target_dir)?;
    set_owner_only_dir(&target_dir);

    on_log("Extracting Tor Expert Bundle...".to_string());
    extract_tar_gz_safe(&data, &target_dir)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for rel in [
            "tor/tor",
            "tor/pluggable_transports/lyrebird",
            "tor/pluggable_transports/obfs4proxy",
            "tor/pluggable_transports/snowflake-client",
        ] {
            let p = target_dir.join(rel);
            if p.is_file()
                && let Ok(meta) = fs::metadata(&p)
            {
                let mut perms = meta.permissions();
                perms.set_mode(0o755);
                let _ = fs::set_permissions(&p, perms);
            }
        }
    }

    on_log(format!(
        "Tor Expert Bundle {TOR_BUNDLE_VERSION} verified and installed"
    ));
    Ok(())
}

#[cfg(target_os = "windows")]
pub async fn install_wintun<F>(paths: &AppPaths, on_log: &mut F) -> Result<()>
where
    F: FnMut(String),
{
    on_log(format!("Downloading Wintun {WINTUN_VERSION}..."));
    let urls = [WINTUN_URL.to_string()];
    let data = download_verified(&urls, Some(WINTUN_SHA256), 16 * 1024 * 1024, on_log).await?;

    let arch_entry = if cfg!(target_arch = "x86_64") {
        "wintun/bin/amd64/wintun.dll"
    } else if cfg!(target_arch = "aarch64") {
        "wintun/bin/arm64/wintun.dll"
    } else {
        "wintun/bin/x86/wintun.dll"
    };

    let cursor = io::Cursor::new(data);
    let mut zip = zip::ZipArchive::new(cursor).context("Invalid Wintun zip archive")?;
    let mut entry = zip
        .by_name(arch_entry)
        .with_context(|| format!("Missing {arch_entry} in Wintun archive"))?;

    let mut dll_bytes = Vec::new();
    entry.read_to_end(&mut dll_bytes)?;

    let dest = paths.engine_dir.join("wintun.dll");
    fs::write(&dest, &dll_bytes)?;
    copy_wintun_beside_exe(&dest)?;
    on_log(format!(
        "Wintun {WINTUN_VERSION} verified and installed ({})",
        dest.display()
    ));
    Ok(())
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
pub async fn install_wintun<F>(_paths: &AppPaths, _on_log: &mut F) -> Result<()>
where
    F: FnMut(String),
{
    Ok(())
}

pub fn copy_wintun_beside_exe(wintun_src: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let target = dir.join("wintun.dll");
            if target != wintun_src && !target.exists() {
                fs::copy(wintun_src, &target)?;
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = wintun_src;
    }
    Ok(())
}

async fn download_verified<F>(
    urls: &[String],
    expected_sha256: Option<&str>,
    max_bytes: usize,
    on_log: &mut F,
) -> Result<Vec<u8>>
where
    F: FnMut(String),
{
    let client = Client::builder()
        .redirect(Policy::limited(5))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .use_rustls_tls()
        .build()?;

    let mut last_err = anyhow::anyhow!("No download URL available");
    for raw_url in urls {
        let parsed = match Url::parse(raw_url) {
            Ok(u) if u.scheme() == "https" => u,
            _ => {
                last_err = anyhow::anyhow!("Non-HTTPS download URL blocked: {raw_url}");
                continue;
            }
        };
        match client.get(parsed).send().await {
            Ok(resp) if resp.status().is_success() => {
                let mut buf = Vec::new();
                let mut stream = resp.bytes_stream();
                while let Some(chunk) = stream.next().await {
                    let bytes = chunk?;
                    if buf.len() + bytes.len() > max_bytes {
                        bail!("Downloaded file exceeds size limit ({max_bytes} bytes)");
                    }
                    buf.extend_from_slice(&bytes);
                }
                if let Some(expected) = expected_sha256 {
                    let mut hasher = Sha256::new();
                    hasher.update(&buf);
                    let actual = hex::encode(hasher.finalize());
                    if !actual.eq_ignore_ascii_case(expected) {
                        bail!(
                            "SHA-256 mismatch for {raw_url}: expected {expected}, got {actual}"
                        );
                    }
                    on_log(format!("Verified SHA-256: {actual}"));
                }
                return Ok(buf);
            }
            Ok(resp) => {
                last_err = anyhow::anyhow!("HTTP {} from {raw_url}", resp.status().as_u16());
                on_log(format!("Download attempt failed: {last_err}"));
            }
            Err(e) => {
                last_err = anyhow::anyhow!("{raw_url}: {e}");
                on_log(format!("Download attempt failed: {last_err}"));
            }
        }
    }
    Err(last_err)
}

fn extract_tar_gz_safe(gz_bytes: &[u8], dest_dir: &Path) -> Result<()> {
    let decoder = GzDecoder::new(io::Cursor::new(gz_bytes));
    let mut archive = Archive::new(decoder);
    let canon_dest = fs::canonicalize(dest_dir)?;

    for entry in archive.entries()? {
        let mut entry = entry?;
        let entry_path = entry.path()?.into_owned();
        if entry_path.is_absolute()
            || entry_path
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            continue;
        }
        let target = canon_dest.join(&entry_path);
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry.header().entry_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            io::copy(&mut entry, &mut out)?;
        }
    }
    Ok(())
}

fn find_tor(paths: &AppPaths, cfg: &AppConfig) -> Option<PathBuf> {
    let exe_name = if cfg!(target_os = "windows") {
        "tor.exe"
    } else {
        "tor"
    };

    if let Some(ref p) = cfg.tor_path {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(p) = std::env::var("NETANET_TOR") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let bundle_dir = paths.engine_dir.join("tor-bundle");
    let explicit = bundle_dir.join("tor").join(exe_name);
    if explicit.is_file() {
        return Some(explicit);
    }
    if let Some(p) = find_file_recursive(&bundle_dir, exe_name, 4) {
        return Some(p);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for rel in [exe_name, &format!("tor/{exe_name}")] {
            let p = dir.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Some(p) = which(exe_name) {
        return Some(p);
    }
    #[cfg(target_os = "linux")]
    for p in ["/usr/bin/tor", "/usr/local/bin/tor", "/usr/sbin/tor"] {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    None
}

fn find_pt(paths: &AppPaths, cfg: &AppConfig, tor_exe: Option<&Path>) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(target_os = "windows") {
        &["lyrebird.exe", "obfs4proxy.exe"]
    } else {
        &["lyrebird", "obfs4proxy"]
    };

    if let Some(ref p) = cfg.pt_path {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(p) = std::env::var("NETANET_PT") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let bundle_dir = paths.engine_dir.join("tor-bundle");
    for name in names {
        let explicit = bundle_dir.join("tor").join("pluggable_transports").join(name);
        if explicit.is_file() {
            return Some(explicit);
        }
    }
    for name in names {
        if let Some(p) = find_file_recursive(&bundle_dir, name, 4) {
            return Some(p);
        }
    }
    if let Some(tor) = tor_exe
        && let Some(tor_dir) = tor.parent()
    {
        for name in names {
            for rel in [
                format!("pluggable_transports/{name}"),
                format!("../pluggable_transports/{name}"),
                name.to_string(),
            ] {
                let p = tor_dir.join(rel);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for name in names {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    for name in names {
        if let Some(p) = which(name) {
            return Some(p);
        }
    }
    #[cfg(target_os = "linux")]
    for p in [
        "/usr/bin/lyrebird",
        "/usr/local/bin/lyrebird",
        "/usr/bin/obfs4proxy",
        "/usr/local/bin/obfs4proxy",
    ] {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    None
}

fn find_geoip(paths: &AppPaths, tor_exe: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let mut dirs_to_check = vec![paths.engine_dir.join("tor-bundle").join("data")];
    if let Some(p) = tor_exe.parent() {
        dirs_to_check.push(p.to_path_buf());
        if let Some(grand) = p.parent() {
            dirs_to_check.push(grand.join("data"));
        }
    }
    #[cfg(target_os = "linux")]
    dirs_to_check.push(PathBuf::from("/usr/share/tor"));

    let mut g4 = None;
    let mut g6 = None;
    for dir in dirs_to_check {
        if g4.is_none() && dir.join("geoip").is_file() {
            g4 = Some(dir.join("geoip"));
        }
        if g6.is_none() && dir.join("geoip6").is_file() {
            g6 = Some(dir.join("geoip6"));
        }
    }
    (g4, g6)
}

fn find_wintun(paths: &AppPaths, cfg: &AppConfig) -> Option<PathBuf> {
    if !cfg!(target_os = "windows") {
        return None;
    }
    if let Some(ref p) = cfg.wintun_path {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let p = dir.join("wintun.dll");
        if p.is_file() {
            return Some(p);
        }
    }
    let local = paths.engine_dir.join("wintun.dll");
    if local.is_file() {
        return Some(local);
    }
    None
}

fn find_file_recursive(root: &Path, filename: &str, max_depth: usize) -> Option<PathBuf> {
    if max_depth == 0 || !root.is_dir() {
        return None;
    }
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            // Skip Tor Expert Bundle's `debug/` symbol directory
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("debug"))
            {
                continue;
            }
            if let Some(found) = find_file_recursive(&p, filename, max_depth - 1) {
                return Some(found);
            }
        } else if p.is_file()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(filename))
        {
            return Some(p);
        }
    }
    None
}

fn which(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[allow(dead_code)]
fn _keep_read_import_used<R: Read>(_r: R) {}
