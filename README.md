# Vaulto

A local-first password manager for Windows, built with Tauri 2 + Svelte 5 and AES-256-GCM encryption.

## Features

- **Master password** unlocks the vault; never stored on disk
- **AES-256-GCM** encryption with Argon2id key derivation (m=64 MB, t=3)
- **Password generator** with configurable charset and length
- **Clipboard auto-clear** — copied password is wiped after 30 seconds
- **Local-first** — vault stored at `%APPDATA%\Vaulto\vault.enc`

## Security model

```
master_password → Argon2id (salt 16 B) → 256-bit key
key + random nonce (12 B) → AES-256-GCM → vault.enc
```

The master password and derived key exist only in memory while the vault is unlocked. All file I/O goes through the Rust backend; the Svelte frontend never touches the vault file directly.

## Development

### Prerequisites

- [Rust](https://rustup.rs/) stable
- Node.js ≥ 18 + pnpm (`npm i -g pnpm`)
- [Tauri prerequisites for Windows](https://tauri.app/start/prerequisites/)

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
# Output: src-tauri/target/release/bundle/nsis/Vaulto_*.exe
```

## Roadmap

| Milestone | Status |
|---|---|
| M1 · Core encryption + scaffolding | ✅ |
| M2 · Tauri commands + basic UI | 🚧 |
| M3 · Full CRUD + password generator | 🚧 |
| M4 · Security hardening | ⬜ |
| M5 · Windows installer | ⬜ |
| Cloud sync (WebDAV) | ⬜ |
