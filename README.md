![Netanet](store_screenshots/feature_graphic_1024x500.png)

# Netanet

Netanet is an open-source censorship-circumvention VPN client for **Android**, **Windows**, and **Linux** built on Tor, Lyrebird pluggable transports (WebTunnel, obfs4), and system-level TUN routing (`hev-socks5-tunnel` on Android, `tun2proxy` + Virtual DNS on desktop).

Both clients share the same connection pipeline: they fetch public Tor bridge lists across multiple mirrors and translation proxies, probe WebTunnel endpoints first, fall back to the Top 100 and backup WebTunnel collector lists when needed, bootstrap Tor over pluggable transports, and verify real end-to-end exit traffic over SOCKS5 (`ATYP=DOMAIN`) + TLS before enabling the system VPN tunnel.

There are no user accounts, no analytics, and no maintainer-operated backend servers.

- Telegram: https://t.me/netanetbaza
- Bluesky: https://bsky.app/profile/netanet.org
- Releases: https://github.com/agichev/netanet/releases/latest
- Security policy & threat model: [SECURITY.md](SECURITY.md) | [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md)

## How It Works

![How Netanet works: device connects to a mirror such as Yandex Translate, then traffic routes through 3 independent Tor nodes to the open web](docs/how-it-works.jpg)

## Platforms

| Platform | Client | Directory | TUN Engine | Autostart / Background |
| --- | --- | --- | --- | --- |
| Android 7.0+ (`arm64-v8a`, `armeabi-v7a`, `x86_64`) | Material You borderless Compose app | [`app/`](app/) | `hev-socks5-tunnel` 2.21.0 + `mapdns` | Android foreground `VpnService` |
| Windows 10/11 (`x86_64`) | Native Rust interactive console & CLI | [`desktop/`](desktop/) | `tun2proxy` + Wintun 0.14.1 + Virtual DNS | Task Scheduler (`HIGHEST`) / `HKCU\...\Run` |
| Linux (`x86_64`) | Native Rust interactive console & CLI | [`desktop/`](desktop/) | `tun2proxy` + `/dev/net/tun` + Virtual DNS | `systemd` (system / user) / XDG autostart |

## Android Screenshots

| Connected | Live Logs | Telemetry |
| :---: | :---: | :---: |
| <img src="store_screenshots/01_connect.png" width="240" alt="Connected screen"> | <img src="store_screenshots/02_live_logs.png" width="240" alt="Connecting logs"> | <img src="store_screenshots/03_telemetry.png" width="240" alt="Live telemetry"> |

| Languages | Regional Onboarding (RU) | Regional Onboarding (FA / RTL) |
| :---: | :---: | :---: |
| <img src="store_screenshots/04_languages.png" width="240" alt="Language picker"> | <img src="store_screenshots/05_regional_ru.png" width="240" alt="Russian onboarding"> | <img src="store_screenshots/06_regional_fa.png" width="240" alt="Persian RTL onboarding"> |

## Installation

### Android

**Direct APK**
1. Download `Netanet-1.7.1-release.apk` from [GitHub Releases](https://github.com/agichev/netanet/releases/latest).
2. Verify its SHA-256 checksum against the release notes.
3. Install the APK on Android 7.0+ (`minSdk 24`, `targetSdk 35`).

**Obtainium (Automatic Updates)**
1. Install [Obtainium](https://github.com/ImranR98/Obtainium).
2. Tap **Add App** and paste:
   ```text
   https://github.com/agichev/netanet
   ```
3. Obtainium tracks GitHub Releases and notifies you when new signed APKs are published.

### Windows (`x86_64`)

1. Download `netanet-windows-x86_64.exe` from [GitHub Releases](https://github.com/agichev/netanet/releases/latest) and verify its SHA-256 checksum.
2. Optionally rename it to `netanet.exe` and place it in a directory on your `PATH` (for example, `%LOCALAPPDATA%\Netanet\bin`).
3. Double-click `netanet.exe` or run `netanet` in PowerShell / Windows Terminal to open the interactive console.
4. On first connection or via menu item `7` (`setup`), Netanet automatically downloads and SHA-256-verifies the official Tor Expert Bundle (`16.0.4`) and Wintun (`0.14.1`).

Privileges:
- **System-wide TUN:** Run PowerShell / `netanet.exe` as **Administrator**.
- **No Administrator rights:** Pass `--socks-only` (or confirm the prompt in the interactive console) to expose a local SOCKS5 proxy at `127.0.0.1:9050`.

Autostart on Windows:
```powershell
# Elevated system TUN at logon (run PowerShell as Administrator; no UAC prompt after setup)
netanet autostart enable

# Standard-user SOCKS5-only mode at logon
netanet autostart enable --mode user --socks-only

# Inspect or remove
netanet autostart status
netanet autostart disable
```

### Linux (`x86_64`)

1. Download `netanet-linux-x86_64` from [GitHub Releases](https://github.com/agichev/netanet/releases/latest) and verify its SHA-256 checksum.
2. Make it executable and install it to `PATH`:
   ```bash
   chmod +x netanet-linux-x86_64
   sudo mv netanet-linux-x86_64 /usr/local/bin/netanet
   ```
3. Run `netanet` to open the interactive console, or run `netanet setup --skip-wintun` to pre-download and SHA-256-verify Tor Expert Bundle (`16.0.4`). System-installed `tor` and `lyrebird` / `obfs4proxy` are also detected automatically.

Privileges:
- **System-wide TUN:** Run with `sudo netanet connect`, or grant capabilities to avoid `sudo` on each run:
  ```bash
  sudo setcap cap_net_admin,cap_net_bind_service+ep /usr/local/bin/netanet
  ```
- **Unprivileged mode:** Pass `--socks-only` to run a local SOCKS5 proxy at `127.0.0.1:9050`.

Autostart on Linux:
```bash
# Systemd service (root, system TUN with CAP_NET_ADMIN / CAP_NET_BIND_SERVICE)
sudo netanet autostart enable

# User-level systemd unit + XDG desktop autostart entry
netanet autostart enable --mode user --socks-only

# Inspect or remove
netanet autostart status
netanet autostart disable
```

## Desktop CLI Usage

Running `netanet` with no arguments (or double-clicking `netanet.exe`) launches an interactive console with an ASCII banner, live connection status, clickable OSC-8 links, and a numbered action menu (`1`–`9`, `h`, `q`).

Direct commands are also available for scripting and automation:

```text
netanet connect [--daemon] [--socks-only] [--socks-port N] [--lang ru] [--refresh] [--ipv6] [--bypass IP/CIDR]
netanet disconnect          # alias: stop
netanet status [--json]
netanet logs [-n N] [-f]
netanet bridges [list|refresh|probe]
netanet autostart [status|enable|disable]
netanet setup [--force] [--tor-path P] [--pt-path P] [--wintun-path P] [--skip-wintun]
netanet config [show|set <key> <value>|reset]
netanet recover             # clean up stale lock/daemon state after an unclean exit
netanet doctor              # check privileges, binaries, TUN driver, and locks
netanet version
```

See [desktop/README.md](desktop/README.md) for desktop-specific details.

## Shared Connection & Censorship-Circumvention Design

- **Three bridge sources in strict priority order:**
  1. `TOR_BRIDGES_WEBTUNNEL.txt` (primary WebTunnel list, tested first)
  2. `TOR_BRIDGES_TOP100.txt` (second fallback pool)
  3. `scriptzteam/Tor-Bridges-Collector-v2` `webtunnel_tested.txt` (third backup WebTunnel mirror)
- **Region-aware mirror & translation-proxy fallback:**
  - Direct mirrors: `raw.githack.com`, `raw.githubusercontent.com`, `cdn.jsdelivr.net`
  - Yandex Translate proxy (`translate.yandex.ru`, `translate.yandex.com`) with on-device HTML parsing when GitHub is blocked or allowlisted
  - Google Translate proxy (`translate.goog`, `translate.google.com`)
  - Fallback order adapts to the selected language (`ru`/`be` prioritize Yandex; `zh` prioritizes jsDelivr/Yandex; other locales prioritize jsDelivr/Google)
- **Two-stage verification & failover:**
  - Parallel TCP/TLS+SNI reachability probing with SSRF protection
  - Live Tor bootstrap monitoring followed by an end-to-end SOCKS5 (`ATYP=DOMAIN`) + verified TLS:443 exit check before bringing up the system TUN tunnel
  - Continuous keepalive checks and automatic failover on desktop; monotonic progress tracking (`[NN%]` while connecting, `[HH:MM:SS]` once connected)
- **DNS leak & routing-loop prevention:**
  - Android: `hev-socks5-tunnel` `mapdns` (`172.19.0.2` -> `198.18.0.0/15`), self-exclusion (`addDisallowedApplication`), and built-in Russian app split tunneling (`RussianApps.kt`) without `QUERY_ALL_PACKAGES`
  - Desktop: `tun2proxy` Virtual DNS (`198.18.0.0/15`, fail-closed DNS address `198.18.0.1`) and explicit `/32`/`/128` bypass routes for the active bridge IP/domain resolved before TUN routes take effect
- **Security hardening:**
  - Strict bridge parser defending against `torrc`/`SETCONF` injection (rejects control chars, quotes, backslashes, semicolons, overlong lines, private/loopback/link-local/IPv4-mapped IPv6 hosts; rebuilds lines strictly from allowlisted parameters)
  - HTTPS-only manual redirect loop (max 5 hops) with SSRF checks and 512 KB bounded response reads
  - Tor `SocksPolicy accept 127.0.0.1` / `SocksPolicy reject *`, authenticated local `ControlPort` (`CookieAuthentication 1` on desktop), owner-only runtime files/sockets, and verified SHA-256 checksums for downloaded desktop engine archives

## Repository Layout

```text
app/                  Android application (Kotlin, Jetpack Compose, NDK hev-socks5-tunnel submodule)
desktop/              Desktop CLI client for Windows & Linux (Rust, tun2proxy, Wintun / /dev/net/tun)
docs/                 Security documentation and Threat Model
fastlane/             Android store metadata, icons, screenshots, and changelogs
fdroid/               F-Droid build recipe metadata
.github/workflows/    CI build and smoke tests for Windows & Linux desktop binaries
SECURITY.md           Vulnerability disclosure policy and release verification keys
```

`app/` remains at the repository root to preserve compatibility with existing tags and F-Droid recipe metadata (`subdir: app`).

## Building from Source

### Android (`app/`)

Prerequisites: JDK 17 or 21, Android SDK platform 35 (`android-35`), NDK `27.3.13750724`, Gradle 8.11.1+.

```bash
git clone --recursive https://github.com/agichev/netanet.git
cd netanet
```

Create `local.properties` pointing to your Android SDK (`sdk.dir=/path/to/Android/Sdk`), optionally create `keystore.properties` for release signing, then run:

```bash
gradle assembleRelease
```

Output: `app/build/outputs/apk/release/app-release.apk`.

### Desktop CLI (`desktop/`)

Prerequisites: Rust 1.90+ (MSVC on Windows, GCC/musl on Linux).

```bash
cd desktop
cargo test
cargo build --release
```

Output: `desktop/target/release/netanet.exe` (Windows) or `desktop/target/release/netanet` (Linux).

## Third-Party Components

**Android**
- `info.guardianproject:tor-android` (0.4.8.22) — Tor daemon and `jtorctl` control client
- `com.netzarchitekten:IPtProxy` (5.10.0) — Lyrebird (`webtunnel`, `obfs4`, `meek_lite`) and Snowflake transports
- `hev-socks5-tunnel` (2.21.0, git submodule at `app/src/main/jni/hev-socks5-tunnel`) — TUN-to-SOCKS5 engine with `mapdns`, built from source via NDK
- Outfit font (`app/src/main/res/font/outfit_semibold.ttf`) — SIL Open Font License

**Desktop**
- `tun2proxy` (0.8.10) & `tproxy-config` (8.0.0) — cross-platform TUN-to-SOCKS5 routing with Virtual DNS
- Official Tor Expert Bundle (16.0.4) — `tor` daemon & `lyrebird` pluggable transport (SHA-256 verified on download)
- Wintun (0.14.1, Windows) — high-performance virtual TUN driver (SHA-256 verified on download)
- `rustls` / `tokio` / `reqwest` / `clap`

## License

GPL-3.0-only. See [LICENSE](LICENSE).
