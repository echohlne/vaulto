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
- **Auto-lock** on inactivity (default 5 min, configurable) or window unfocus (default 2 min, configurable)
- **Configurable scheduled backups** — encrypted copies kept beside the vault (retention: 7)
- **Unlock throttle** — 3 failures → 5-minute cooldown, doubling to a 1-hour cap, persisted across restarts
- **Local-only** — no network requests; entry list avatars are generated locally
- **Minimal attack surface** — no fs/shell/dialog Tauri plugins; capabilities limited to `core:default`

## Security model

Vaulto uses a DEK-wrapping envelope (format v2):

```
master_password → Argon2id (random 16 B salt, m=64 MB, t=3, p=1) → 256-bit KEK
KEK + AES-256-GCM → wraps a random 32-byte DEK
DEK + AES-256-GCM → encrypts vault payload (entries + audit log)

vault.enc layout (v2):
  [0x02 version][m_kib:4][t:4][p:4][salt:16][wrap_nonce:12]
  [wrapped_DEK:48][data_nonce:12][ciphertext + 16 B GCM tag]
```

Changing the master password re-wraps the DEK without re-encrypting the data ciphertext. The GCM authentication tag detects any tampering. The vault IO lock serialises all reads and writes so concurrent or concurrent-then-write sequences (e.g. password change) cannot corrupt the file.

**Unlock throttle**: 3 consecutive failures trigger a 5-minute lockout; each further failure doubles the cooldown (exponential backoff, capped at 1 hour). Throttle state survives restart.

**Master password policy**: minimum 12 characters with at least 2 of: uppercase, lowercase, digit, ASCII symbol.

Vault file location: `%APPDATA%\Vaulto\vault.enc`  
Backup snapshot (pre-write): `%APPDATA%\Vaulto\vault.enc.bak`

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
