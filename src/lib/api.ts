// Central invoke wrapper for all Vaulto Tauri commands.
import { invoke } from "@tauri-apps/api/core";

export interface EntryMeta {
  id: string;
  title: string;
  kind: string;
  username: string;
  url: string;
  /** True when the entry has a TOTP secret; use getTotpSecret() to retrieve it. */
  has_totp: boolean;
  notes: string;
  tags: string[];
  created_at: string;
  updated_at: string;
}

export interface EntryInput {
  title: string;
  kind: string;
  username: string;
  password: string;
  url: string;
  totp_secret: string;
  /** When true, erase the existing TOTP secret on update (backend field clear_totp). */
  clear_totp?: boolean;
  notes: string;
  tags: string[];
}

/** Structured rejection payload returned by Tauri invoke for AppError. */
export interface VaultErrorPayload {
  code?: string;
  message?: string;
}

/**
 * Extract a user-facing message from an invoke rejection.
 * The backend serializes AppError as `{ code, message }`; older/foreign errors
 * may be Error objects or plain strings (N1).
 */
export function errMsg(e: unknown): string {
  if (e == null) return '操作失败';
  if (typeof e === 'object') {
    const obj = e as VaultErrorPayload;
    if (typeof obj.message === 'string' && obj.message.trim()) {
      return obj.message;
    }
  }
  let s = e instanceof Error ? e.message : String(e);
  s = s.replace(/^(Uncaught\s+)?(Error:\s*)?/i, '').trim();
  return s || '操作失败';
}

/** Extract the machine-readable code from a structured rejection, '' otherwise. */
export function errCode(e: unknown): string {
  if (e && typeof e === 'object') {
    const code = (e as VaultErrorPayload).code;
    if (typeof code === 'string') return code;
  }
  return '';
}

/** Format a timestamp string from Rust in the user's LOCAL timezone.
 *  Timestamp parsing is delegated to tsToMs (single source). */
export function formatTs(ts: string): string {
  const ms = tsToMs(ts);
  if (ms === null) return ts;
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export const api = {
  vaultStatus: (): Promise<"Uninitialized" | "Locked" | "Unlocked"> =>
    invoke("vault_status"),
  createVault: (masterPassword: string): Promise<void> =>
    invoke("create_vault", { masterPassword }),
  unlock: (masterPassword: string): Promise<void> =>
    invoke("unlock", { masterPassword }),
  unlockCooldown: (): Promise<number> =>
    invoke("unlock_cooldown"),
  lock: (): Promise<void> => invoke("lock"),
  listEntries: (): Promise<EntryMeta[]> => invoke("list_entries"),
  getPassword: (entryId: string): Promise<string> =>
    invoke("get_password", { entryId }),
  getTotpSecret: (entryId: string): Promise<string> =>
    invoke("get_totp_secret", { entryId }),
  addEntry: (entry: EntryInput): Promise<EntryMeta> =>
    invoke("add_entry", { entry }),
  updateEntry: (entryId: string, entry: EntryInput): Promise<void> =>
    invoke("update_entry", { entryId, entry }),
  deleteEntry: (entryId: string): Promise<void> =>
    invoke("delete_entry", { entryId }),
  generatePassword: (opts: GenerateOptions): Promise<string> =>
    invoke("generate_password", { opts }),
  copyPassword: (entryId: string): Promise<void> =>
    invoke("copy_password", { entryId }),
  copyUsername: (entryId: string): Promise<void> =>
    invoke("copy_username", { entryId }),
  copyTotpSecret: (entryId: string): Promise<void> =>
    invoke("copy_totp_secret", { entryId }),
  changeMasterPassword: (oldPassword: string, newPassword: string): Promise<void> =>
    invoke("change_master_password", { oldPassword, newPassword }),
  listAuditLogs: (): Promise<AuditLog[]> =>
    invoke("list_audit_logs"),
  getVaultLocation: (): Promise<[string, boolean]> =>
    invoke("get_vault_location"),
  setVaultLocation: (newDir: string, deleteOld: boolean): Promise<void> =>
    invoke("set_vault_location", { newDir, deleteOld }),
  resetVaultLocation: (deleteCustom: boolean): Promise<void> =>
    invoke("reset_vault_location", { deleteCustom }),
  defaultExportPath: (format: string): Promise<string> =>
    invoke("default_export_path", { format }),
  defaultNativeExportPath: (): Promise<string> =>
    invoke("default_native_export_path"),
  exportVault: (format: string, path: string, overwrite = false): Promise<number> =>
    invoke("export_vault", { format, path, overwrite }),
  importVault: (format: string, path: string): Promise<ImportResult> =>
    invoke("import_vault", { format, path }),
  exportVaultNative: (path: string, overwrite = false): Promise<void> =>
    invoke("export_vault_native", { path, overwrite }),
  importVaultNative: (path: string): Promise<void> =>
    invoke("import_vault_native", { path }),
  getBackupInterval: (): Promise<number> =>
    invoke("get_backup_interval"),
  setBackupInterval: (secs: number): Promise<void> =>
    invoke("set_backup_interval", { secs }),
  runBackupNow: (): Promise<string> =>
    invoke("run_backup_now"),
  getAutoLockOptions: (): Promise<{ idle_lock_secs: number; unfocus_lock_secs: number }> =>
    invoke("get_auto_lock_options"),
  setAutoLockOptions: (idleLockSecs: number, unfocusLockSecs: number): Promise<void> =>
    invoke("set_auto_lock_options", { idleLockSecs, unfocusLockSecs }),
  bakExists: (): Promise<boolean> =>
    invoke("bak_exists"),
  restoreFromBak: (masterPassword: string): Promise<void> =>
    invoke("restore_from_bak", { masterPassword }),
};

/** Parse a YYYY-MM-DD string as local midnight (not UTC). */
export function localDayStart(s: string): number {
  const [y, m, d] = s.split('-').map(Number);
  if (isNaN(y) || isNaN(m) || isNaN(d)) return 0;
  return new Date(y, m - 1, d).getTime();
}

/** Parse a YYYY-MM-DD string as local end-of-day (23:59:59.999). */
export function localDayEnd(s: string): number {
  const [y, m, d] = s.split('-').map(Number);
  if (isNaN(y) || isNaN(m) || isNaN(d)) return Infinity;
  return new Date(y, m - 1, d, 23, 59, 59, 999).getTime();
}

/**
 * Convert an AuditLog timestamp to milliseconds since epoch.
 * Handles both "unix:<seconds>" (current format) and ISO-8601 strings
 * (legacy vaults). Returns null when the value cannot be parsed so the
 * caller can decide whether to include or exclude the record.
 */
export function tsToMs(ts: string): number | null {
  if (ts.startsWith('unix:')) {
    const n = parseInt(ts.slice(5), 10);
    if (isNaN(n)) return null;
    return n * 1000;
  }
  // ISO-8601 fallback
  const ms = Date.parse(ts);
  if (isNaN(ms)) return null;
  return ms;
}

/**
 * Filter and sort audit logs for display.
 * - `action`: 'all' or a specific action code
 * - `dateFrom`/`dateTo`: YYYY-MM-DD strings (empty = no bound)
 * Records with unparseable timestamps are excluded when a date filter is
 * active (they cannot be placed on the timeline), and included when no date
 * filter is set — the safest and most honest behaviour.
 */
export function filterLogs(
  logs: AuditLog[],
  action: string,
  dateFrom: string,
  dateTo: string,
): AuditLog[] {
  const hasDateFilter = !!dateFrom || !!dateTo;
  const from = dateFrom ? localDayStart(dateFrom) : -Infinity;
  const to   = dateTo   ? localDayEnd(dateTo)     :  Infinity;

  const result = [...logs].reverse(); // newest-first

  return result.filter(l => {
    if (action !== 'all' && l.action !== action) return false;

    if (hasDateFilter) {
      const ms = tsToMs(l.ts);
      // Unparseable timestamps are excluded when a date filter is active.
      if (ms === null) return false;
      if (ms < from || ms > to) return false;
    }

    return true;
  });
}

export interface AuditLog {
  ts: string;
  action: string;
  detail: string;
  label?: string;
}

export interface ImportResult {
  imported: number;
  skipped: number;
  errors: string[];
}

export interface GenerateOptions {
  length: number;
  useUpper: boolean;
  useLower: boolean;
  useDigit: boolean;
  useSymbol: boolean;
}
