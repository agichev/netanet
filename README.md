![Netanet](store_screenshots/feature_graphic_1024x500.png)

# Netanet

Netanet is a minimalist Android VPN client powered by Tor, Lyrebird pluggable transports (WebTunnel, obfs4), and `hev-socks5-tunnel`. It fetches Tor bridge lists automatically, probes WebTunnel bridges first, falls back to the Top 100 and backup WebTunnel collector lists when needed, and verifies real end-to-end SOCKS5 exit traffic before bringing up the system VPN tunnel.

Telegram: https://t.me/netanetbaza

## Screenshots

| Connected | Live Logs | Telemetry |
| :---: | :---: | :---: |
| <img src="store_screenshots/01_connect.png" width="240" alt="Connected screen"> | <img src="store_screenshots/02_live_logs.png" width="240" alt="Connecting logs"> | <img src="store_screenshots/03_telemetry.png" width="240" alt="Live telemetry"> |

| Languages | Regional Onboarding (RU) | Regional Onboarding (FA / RTL) |
| :---: | :---: | :---: |
| <img src="store_screenshots/04_languages.png" width="240" alt="Language picker"> | <img src="store_screenshots/05_regional_ru.png" width="240" alt="Russian onboarding"> | <img src="store_screenshots/06_regional_fa.png" width="240" alt="Persian RTL onboarding"> |

## Installation

### Direct Download

Download the latest signed APK from [GitHub Releases](https://github.com/agichev/netanet/releases/latest) and verify its SHA-256 checksum listed in the release notes.

### Obtainium (Automatic Updates)

1. Install [Obtainium](https://github.com/ImranR98/Obtainium) on your Android device.
2. Open Obtainium and tap **Add App**.
3. Paste the repository URL:
   ```
   https://github.com/agichev/netanet
   ```
4. Tap **Add**. Obtainium will track GitHub Releases and notify you when new signed APKs are published.

## Features

- Automatic bridge loading from:
  - `TOR_BRIDGES_WEBTUNNEL.txt` (primary WebTunnel list, tested first)
  - `TOR_BRIDGES_TOP100.txt` (second fallback pool)
  - `scriptzteam/Tor-Bridges-Collector-v2` `webtunnel_tested.txt` (third backup WebTunnel mirror)
- Multi-mirror and translation-proxy fallback with on-device HTML parsing:
  - Direct mirrors: `raw.githack.com`, `raw.githubusercontent.com`, `cdn.jsdelivr.net`
  - Yandex Translate proxy (`translate.yandex.ru`, `translate.yandex.com`) for regions where GitHub is blocked or whitelisted
  - Google Translate proxy (`translate.goog`, `translate.google.com`)
  - Fallback order adapts to the selected language (`ru`/`be` prioritize Yandex; `zh` prioritizes jsDelivr/Yandex; other locales prioritize jsDelivr/Google)
- Two-stage real bridge verification:
  - TCP + TLS handshake probe with SNI for WebTunnel endpoints, TCP connect probe for obfs4/direct bridges
  - Live Tor bootstrap monitoring followed by an actual SOCKS5 `ATYP=DOMAIN` HTTP check before marking the session as connected
- Full-device VPN tunnel via `VpnService` and `hev-socks5-tunnel` 2.21.0 with `mapdns` (`172.19.0.2` -> `198.18.0.0/15`) so DNS resolution stays inside Tor
- Self-exclusion (`addDisallowedApplication`) and built-in Russian app split tunneling (`RussianApps.kt`) so local banking, government, marketplace, delivery, media, and telecom apps bypass the tunnel without requiring `QUERY_ALL_PACKAGES`
- Live session telemetry and English connection log stream on the main screen (app version header and stage percentages while connecting, wall-clock timestamps after connection)
- Cancel a pending connection by tapping the percentage indicator; disconnect an active session by tapping the Disconnect label
- First-run onboarding with 11 languages (`en`, `ru`, `fa`, `zh`, `tr`, `ar`, `uk`, `be`, `es`, `my`, `vi`), RTL support (`fa`, `ar`), and system locale recommendation

## Architecture

- `app/src/main/java/app/netanet/vpn/data/BridgeParser.kt` — Parses plaintext and HTML-wrapped bridge lists into typed bridge entries (`WEBTUNNEL`, `OBFS4`, `MEEK_LITE`, `SNOWFLAKE`, `VANILLA`).
- `app/src/main/java/app/netanet/vpn/data/BridgeRepository.kt` — Region-aware mirror fetching, HTML extraction, and local caching.
- `app/src/main/java/app/netanet/vpn/data/RussianApps.kt` — Curated package list bypassed from the VPN tunnel.
- `app/src/main/java/app/netanet/vpn/net/BridgeTester.kt` — Parallel reachability probing with latency measurement.
- `app/src/main/java/app/netanet/vpn/net/SocksProbe.kt` — Raw SOCKS5 (`ATYP=DOMAIN`) verifier confirming remote DNS resolution and exit HTTP reachability.
- `app/src/main/java/app/netanet/vpn/vpn/TorEngine.kt` — Manages `IPtProxy` pluggable transports and `TorService` lifecycle, dynamic bridge switching via `TorControlConnection`, and bootstrap tracking.
- `app/src/main/java/app/netanet/vpn/vpn/NetanetVpnService.kt` — Foreground `VpnService` managing the TUN interface, `hev-socks5-tunnel`, stats polling, and tunnel logs.
- `app/src/main/java/app/netanet/vpn/vpn/VpnOrchestrator.kt` — Coordinates bridge fetching, priority probing, monotonic progress tracking, retry cycles, and post-connect telemetry.
- `app/src/main/java/app/netanet/vpn/ui/screens/` — Borderless monochrome Compose UI (`HomeScreen`, `OnboardingScreen`).

## Requirements

- Android 7.0+ (`minSdk 24`, `targetSdk 35`)
- ABIs: `arm64-v8a`, `armeabi-v7a`, `x86_64`

## Building

Prerequisites:
- JDK 17 or 21
- Android SDK with platform 35 (`android-35`) and NDK `27.3.13750724`
- Gradle 8.11.1+

1. Clone with submodules (required for `hev-socks5-tunnel` source build):
   ```bash
   git clone --recursive https://github.com/agichev/netanet.git
   cd netanet
   ```
2. Create `local.properties` in the repository root pointing to your Android SDK:
   ```properties
   sdk.dir=/path/to/Android/Sdk
   ```
3. Optional release signing: create `keystore.properties` in the repository root:
   ```properties
   storeFile=netanet-release.jks
   storePassword=YOUR_STORE_PASSWORD
   keyAlias=netanet
   keyPassword=YOUR_KEY_PASSWORD
   ```
   If `keystore.properties` is absent, release builds fall back to the debug signing config.
4. Build the APK:
   ```bash
   gradle assembleRelease
   ```
   Output: `app/build/outputs/apk/release/app-release.apk`.

## Third-Party Components

- `info.guardianproject:tor-android` (0.4.8.22) — Tor daemon and `jtorctl` control client
- `com.netzarchitekten:IPtProxy` (5.10.0) — Lyrebird (`webtunnel`, `obfs4`, `meek_lite`) and Snowflake transports
- `hev-socks5-tunnel` (2.21.0, git submodule at `app/src/main/jni/hev-socks5-tunnel`) — TUN-to-SOCKS5 engine with `mapdns`, built from source via NDK
- Outfit font (`app/src/main/res/font/outfit_semibold.ttf`) — SIL Open Font License
