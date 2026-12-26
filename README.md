# Vaulto

A local-first password manager for Windows, built with Tauri 2 + Svelte 5.

Vault file is encrypted at rest with AES-256-GCM. The master password and derived key exist only in memory while the vault is unlocked and are never written to disk.

## Features

- **AES-256-GCM** encryption with Argon2id key derivation (m=64 MB, t=3, p=1)
- **Full entry CRUD** — title, username, password, URL, notes
- **Password generator** with configurable charset, length, and strength preview
- **One-click copy** of password and username via native clipboard (no WebView API)
- **Clipboard auto-clear** — copied password wiped after 30 seconds
- **Clipboard guard on lock** — clears clipboard only if Vaulto's password is still there
- **Auto-lock** on 5 min inactivity or 2 min window unfocus
- **Unlock throttle** — 5 attempts, then exponential backoff (5 s → 300 s)
- **Local-only** — no network requests; entry list avatars are generated locally
- **Minimal attack surface** — no fs/shell/dialog Tauri plugins; capabilities limited to `core:default`

## Security model

```
master_password → Argon2id (salt 16 B, m=64 MB, t=3, p=1) → 256-bit key
key + random nonce (12 B) → AES-256-GCM → vault.enc

vault.enc layout: [0x01 version][salt 16 B][nonce 12 B][ciphertext + 16 B GCM tag]
```

The salt is fixed on first creation and reused on every save so the vault can always be reopened with the correct password. Only the nonce is refreshed per write. Tampering with the ciphertext is detected by the GCM authentication tag.

Vault file location: `%APPDATA%\Vaulto\vault.enc`

## Development

### Prerequisites

- [Rust](https://rustup.rs/) stable toolchain
- Node.js ≥ 18 + pnpm (`npm i -g pnpm`)
- [Tauri v2 prerequisites for Windows](https://v2.tauri.app/start/prerequisites/) (WebView2, VS Build Tools)

### Run in development

```bash
pnpm install
pnpm tauri dev
```

### Run Rust tests

```bash
cd src-tauri
cargo test
```

### Build installer

```bash
pnpm tauri build
# Output: src-tauri/target/release/bundle/nsis/Vaulto_1.0.0_x64-setup.exe
#         src-tauri/target/release/bundle/msi/Vaulto_1.0.0_x64_en-US.msi
```

### Regenerate app icon

```bash
node scripts/gen-icon.mjs   # writes icon-source.png
pnpm tauri icon icon-source.png
```

## Roadmap

| Milestone | Status |
|---|---|
| M1 · Core encryption + scaffolding | ✅ |
| M2 · Tauri commands + basic UI | ✅ |
| M3 · Full CRUD + password generator | ✅ |
| M4 · Security hardening | ✅ |
| M5 · Windows installer | ✅ |
| Cloud sync (WebDAV) | ⬜ |
| Import/export (Bitwarden + 1Password CSV) | ✅ |
| Windows Hello unlock | ⬜ |
