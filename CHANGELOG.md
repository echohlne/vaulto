# Changelog

All notable changes to Vaulto are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versioning follows [SemVer](https://semver.org/).

## [1.0.0] — 2026-12-24

First stable release. Windows local password manager with end-to-end
encryption (AES-256-GCM + Argon2id), master password never written to disk.

### Added
- Vault lifecycle: create / unlock / lock, vault file at `%APPDATA%\Vaulto\vault.enc`
- Full entry CRUD with metadata-only listing (passwords never enter the UI list path)
- Password generator with charset and length controls plus strength preview
- One-click copy of password and username via native clipboard (arboard)
- Clipboard auto-clear 30 s after copying a password
- Conditional clipboard wipe on lock: clears only if the clipboard still holds
  the password Vaulto itself placed there
- Auto-lock on 5 minutes of inactivity and 2 minutes of window unfocus
- Unlock failure throttling: 5 attempts, then exponential backoff
  (5 s base, doubling, capped at 300 s) with on-screen countdown
- Versioned vault file format with automatic migration of legacy files on load
- Full multi-size icon set (ICO / ICNS / PNG / store logos) generated from a
  programmatic padlock design
- Minimal Tauri capabilities (`core:default` only); no fs/shell/dialog plugins

### Fixed
- Persist reuses the original salt so the vault can never lock itself out
- Editing an entry no longer wipes notes or replaces the password with an
  empty string (empty password input means "keep existing")
- Entry list avatars are generated locally; no favicon requests leave the machine
