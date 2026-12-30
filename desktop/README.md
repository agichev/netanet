# Netanet CLI (Windows & Linux)

Command-line desktop client for Netanet (`netanet` / `netanet.exe`) built in Rust with feature parity to the Android app:

- Three-source bridge loading in strict order:
  1. Primary WebTunnel list (`TOR_BRIDGES_WEBTUNNEL.txt`)
  2. Top 100 list (`TOR_BRIDGES_TOP100.txt`)
  3. Backup WebTunnel collector (`scriptzteam/Tor-Bridges-Collector-v2` `webtunnel_tested.txt`)
- Region-aware mirror fallback (`raw.githack.com`, `raw.githubusercontent.com`, `cdn.jsdelivr.net`, Yandex Translate, Google Translate) with hardened HTML parsing on device.
- Two-stage verification: parallel TCP/TLS+SNI reachability probing, Tor bootstrap via `CookieAuthentication`, and end-to-end SOCKS5 (`ATYP=DOMAIN`) + verified TLS:443 exit probe.
- System-wide TUN tunnel via `tun2proxy` + Virtual DNS (`198.18.0.0/15`, fail-closed DNS address `198.18.0.1`) and automatic `/32`/`/128` bypass routes for the active bridge IP so Tor/lyrebird traffic never loops.
- Native OS autostart:
  - Windows: Task Scheduler (`ONLOGON`, `HIGHEST`) for elevated TUN mode, or `HKCU\...\Run` for user `--socks-only` mode.
  - Linux: `systemd` system unit (`/etc/systemd/system/netanet.service` with `CAP_NET_ADMIN CAP_NET_BIND_SERVICE`), `systemd --user` unit, and XDG desktop autostart entry.
- Authenticated local daemon IPC:
  - Linux: Unix domain socket (`0600`).
  - Windows: loopback TCP with a random 32-byte bearer token stored in `daemon.json`.
- Verified engine bootstrap (`netanet setup`): downloads official Tor Expert Bundle `16.0.4` and (on Windows) Wintun `0.14.1` with hardcoded SHA-256 verification and safe archive extraction, or uses system `tor` / `lyrebird` / `obfs4proxy`.

## Build

Requires Rust 1.90+ (MSVC on Windows, GCC/musl toolchain on Linux).

```bash
cd desktop
cargo build --release
```

Output:
- Windows: `desktop/target/release/netanet.exe`
- Linux: `desktop/target/release/netanet`

## Usage

Run `netanet` with no arguments (or double-click `netanet.exe`) to open the interactive console with menu actions, live status, clickable community links, and command help. Direct subcommands are also supported:

```bash
# Check environment, privileges, and installed binaries
netanet doctor

# Download and SHA-256-verify Tor Expert Bundle (+ wintun.dll on Windows)
netanet setup

# Connect system-wide TUN (run as Administrator on Windows or root/CAP_NET_ADMIN on Linux)
netanet connect

# Connect detached in background
netanet connect --daemon

# Connect without admin/root privileges (local SOCKS5 only on 127.0.0.1:9050)
netanet connect --socks-only

# Inspect state, logs, and bridges
netanet status
netanet logs -f
netanet bridges refresh
netanet bridges probe

# Disconnect running daemon
netanet disconnect

# Native autostart
netanet autostart enable
netanet autostart status
netanet autostart disable

# Settings
netanet config show
netanet config set lang ru
netanet config set socks_port 9050
netanet config set bypass 192.168.1.0/24

# Clean up stale lock/daemon files after an unclean shutdown
netanet recover
```

## Security Notes

- Only `https://` URLs are allowed for bridge lists, redirects (max 5 hops), and downloads.
- Bridge parser rejects control characters, quotes, backslashes, and semicolons, validates IPv4/IPv6/host/port/fingerprint, blocks private/loopback/link-local/IPv4-mapped IPv6 addresses, and reconstructs `Bridge` lines from allowlisted parameters only.
- Tor runs with `SocksPolicy accept 127.0.0.1`, `SocksPolicy reject *`, and `CookieAuthentication 1`.
- Runtime files and IPC sockets use owner-only permissions (`0600`/`0700`) on Unix.
- Prebuilt Tor Expert Bundle and Wintun archives are verified against hardcoded SHA-256 checksums before extraction.
