# Security Policy

## Supported Versions

Security fixes are provided for the latest release line only.

| Version | Supported |
| --- | --- |
| 1.7.x | Yes |
| < 1.7.0 | No |

## Reporting a Vulnerability

Do not open public GitHub issues for suspected security vulnerabilities.

Report vulnerabilities privately through **GitHub Security Advisories** (Private Vulnerability Reporting) in this repository:

https://github.com/agichev/netanet/security/advisories/new

For urgent coordination if GitHub is unavailable, you may also reach the maintainer via the project channel listed in `README.md`. Avoid sending unredacted logs, crash dumps containing personal data, or live private bridge credentials in public chats.

Please include:
- Affected version (and Android version / device ABI if relevant)
- Component or file path (`BridgeParser`, `BridgeRepository`, `SocksProbe`, `TorEngine`, `NetanetVpnService`, etc.)
- Steps to reproduce or a minimal proof of concept
- Expected impact

## Response Targets

This project is maintained by an independent developer. Best-effort targets:
- Acknowledgement: within 7 days
- Initial triage and severity assessment: within 14 days
- Public disclosure: coordinated after a patched release is published

## Release Verification

Official APKs are published exclusively on GitHub Releases:
https://github.com/agichev/netanet/releases

Each release includes the APK SHA-256 checksum and the signing certificate SHA-256 digest:
- Release signing certificate SHA-256: `86dbad775b598838700b595e9d3bcb4bfd66ef8ad142ed338c3faf08d736ef56`

Do not install APKs signed with a different certificate.

## Security Architecture & Threat Model

See [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) for trust boundaries, adversaries in scope, current mitigations, known limitations, and priority areas for independent review.
