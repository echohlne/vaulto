// events.rs — typed event channel names shared between Rust emitters and the
// frontend listener (src/lib/events.ts mirrors these constants).
use tauri::Emitter;

pub const VAULT_AUTO_LOCKED: &str = "vault-auto-locked";
pub const VAULT_LOCKED: &str = "vault-locked";
pub const VAULT_UNLOCKED: &str = "vault-unlocked";

/// Emit an application event; failures are swallowed — event delivery is
/// best-effort UI signalling, never a data-path step.
pub fn emit(handle: &tauri::AppHandle, event: &str) {
    let _ = handle.emit(event, ());
}
