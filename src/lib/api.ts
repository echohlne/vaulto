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
  notes: string;
  tags: string[];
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
  renameTag: (old: string, newTag: string): Promise<void> =>
    invoke("rename_tag", { old, new: newTag }),
  deleteTag: (tag: string): Promise<void> =>
    invoke("delete_tag", { tag }),
  defaultExportPath: (format: string): Promise<string> =>
    invoke("default_export_path", { format }),
  exportVault: (format: string, path: string, overwrite = false): Promise<number> =>
    invoke("export_vault", { format, path, overwrite }),
  importVault: (format: string, path: string): Promise<ImportResult> =>
    invoke("import_vault", { format, path }),
};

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
