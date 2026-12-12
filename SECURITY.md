# Security policy

## Supported versions

PacketBoss is in active alpha. Security fixes target the latest published `desktop-v*` GitHub Release and the current `main` branch.

## Reporting a vulnerability

Please **do not** open a public GitHub issue for security-sensitive reports (especially anything involving SSH keys, local workspace credentials, privilege escalation, or WebView navigation).

Email the maintainer through the contact listed on the [GitHub profile for bdwilliams](https://github.com/bdwilliams), or open a [private security advisory](https://github.com/bdwilliams/packetboss/security/advisories/new) on the repository when available.

Include:

- PacketBoss version (window title or Settings build id)
- OS and whether the app was elevated
- Steps to reproduce
- Impact assessment (local data exposure, remote code execution, etc.)

## Scope notes

- Router enrichment uses **read-only SSH** against a device you configure. Keep private keys and known-hosts files in the local workspace; never commit them.
- PacketBoss does not open a TCP listener for the embedded UI; assets are served in-process to the WebView.
- Releases may be **unsigned** during alpha. Prefer verifying SHA-256 checksums published with each release.

## Out of scope

- Social engineering against router credentials
- Issues that require already-compromised local admin on the gaming PC
- Third-party game anti-cheat behavior that blocks OCR or capture
