# Changelog

All notable changes to Vaulto are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versioning follows [SemVer](https://semver.org/).

## [1.1.0] — 2026-12-28

### Added
- Vault format v2: DEK-wrapping envelope (master password derives KEK → wraps random DEK); changing the master password re-wraps the DEK without re-encrypting data
- TOTP support: add/update/clear TOTP secrets per entry; one-click copy with 30-second clipboard clear
- System tray: show/hide window, lock vault, quit
- Configurable auto-lock: idle timeout and unfocus timeout, adjustable in settings
- Scheduled backups: encrypted vault copies beside the vault file, retained for 7 versions; manual "back up now" button
- Native encrypted import/export (`.vaulto` files) with locked-state enforcement
- CSV import/export for Bitwarden and 1Password formats; formula injection guard on export; `;;` tag separator for 1Password tags that contain `;`
- Audit log viewer with per-action filter and date range filter
- `.bak` snapshot recovery: settings panel shows "从快照恢复" button when `vault.enc.bak` exists; requires locked state; defers audit event to next unlock
- Content protection: `setContentProtected(true)` while unlocked to block screenshots and screen recorders
- In-app confirmation dialogs (replace all native `confirm()` calls)
- Password strength preview on create/change vault screens

### Changed
- Unlock throttle raised to 3 failures → 5-minute lockout, exponential doubling, capped at 1 hour; throttle state now **persisted across restarts** (X4)
- Master password policy raised to ≥ 12 characters + ≥ 2 character classes; enforced at both create and change, same function for both (S1 / S7)
- Password generator minimum length raised to 12
- Auto-lock "idle" option now represented as an explicit 300-second value; `0` is no longer accepted as "use default" (S6)
- Config writes abort if the config file exists but cannot be read, preventing silent clobber of `vault_dir` (Y5)
- Vault IO serialised with a static write lock; `change_password_at` holds the lock across the full read-modify-write (X3)
- `lock_session_with_event` is the single implementation for all three lock paths (command, auto-lock, tray), including clipboard clear, content protection, and event emit (S8 / X9)
- Auto-lock thread reads config from `AppStateInner.config_cache` instead of disk on every tick (S10)
- Directory migration and native import now require locked state (S11 / X2)
- Background threads (auto-lock, scheduled backup) wrapped with `catch_unwind` panic guards (X7)
- Quit path locks the vault, flushes deferred audit, and clears the clipboard before `exit(0)` (X8)
- Atomic vault writes use a PID-qualified temp filename to prevent collision (Y16)
- Frontend listens to both `vault-locked` **and** `vault-auto-locked` events, so tray lock and command lock both refresh the UI to the locked screen (X1)

### Fixed
- Sensitive fields (`password`, `totp_secret`) redacted in `Debug` output for `Entry`, `EntryMeta`, `EntryInput`, `ImportRow`
- `EntryMeta` never carries raw password or TOTP seed (batch list path)
- All entry commands share a single `validate_entry_input()` function; title, password, username, URL, notes, and tag fields all have length limits (S1 / S2)
- TOTP secrets validated on write; invalid seeds are rejected instead of persisting silently (S3)
- Unknown export format is rejected instead of silently falling back to Bitwarden (S4)
- `default_export_path` also rejects unknown formats (S4)
- `unfocus_lock_secs = 0` correctly means "disabled"; `idle_lock_secs = 0` now rejected (S6)
- Password strength counting uses Unicode code-point length (`[...pw].length`) to match Rust `chars().count()`, so passwords with multi-byte characters pass the same threshold on both sides (S7)
- Audit constant `BACKUP_CREATED` added to the label map and exhaustive test; `BAK_RESTORED` added for `.bak` recovery (X13 / X14)
- `pending_bak_restored` flag persisted to `auth_state.json` so deferred audit survives a restart between recovery and next unlock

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
