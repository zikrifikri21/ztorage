# Security policy

## Supported versions

Only the latest release receives security fixes.

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Use GitHub's private reporting instead:
**Security tab → Report a vulnerability**. We aim to reply within a few days. Please include steps to reproduce, the affected version and your OS.

## How Ztorage handles your data

- Access keys and tokens are stored in the operating system's keychain (Windows Credential Manager, macOS Keychain, Secret Service on Linux). Only the connection name and type are written to `connections.json` in the app data folder.
- Ztorage talks only to the storage providers you connect. It has no telemetry, analytics or update pings.
- Uploads and downloads never overwrite existing files; deleting is always confirmed first.
- Release builds on macOS are ad-hoc signed but **not notarized**; verify downloads come from this repository's Releases page.
