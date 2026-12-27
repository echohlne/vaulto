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

/** Format a timestamp string from Rust in the user's LOCAL timezone. */
export function formatTs(ts: string): string {
  if (ts.startsWith('unix:')) {
    const secs = parseInt(ts.slice(5), 10);
    if (!isNaN(secs)) {
      const d = new Date(secs * 1000);
      const pad = (n: number) => String(n).padStart(2, '0');
      return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
    }
  }
  return ts;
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
  exportVault: (format: string, path: string, overwrite = false): Promise<number> =>
    invoke("export_vault", { format, path, overwrite }),
  importVault: (format: string, path: string): Promise<ImportResult> =>
    invoke("import_vault", { format, path }),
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
