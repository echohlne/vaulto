// Central invoke wrapper for all Vaulto Tauri commands.
import { invoke } from "@tauri-apps/api/core";

export interface EntryMeta {
  id: string;
  title: string;
  username: string;
  url: string;
  notes: string;
  tags: string[];
  created_at: string;
  updated_at: string;
}

export interface EntryInput {
  title: string;
  username: string;
  password: string;
  url: string;
  notes: string;
  tags: string[];
}

/** Format a timestamp string from Rust. Legacy `unix:<secs>` values are
 *  converted to a readable date; new values are already `YYYY-MM-DD HH:MM`. */
export function formatTs(ts: string): string {
  if (ts.startsWith('unix:')) {
    const secs = parseInt(ts.slice(5), 10);
    if (!isNaN(secs)) {
      const d = new Date(secs * 1000);
      const pad = (n: number) => String(n).padStart(2, '0');
      return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`;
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
  changeMasterPassword: (oldPassword: string, newPassword: string): Promise<void> =>
    invoke("change_master_password", { oldPassword, newPassword }),
  listAuditLogs: (): Promise<AuditLog[]> =>
    invoke("list_audit_logs"),
};

export interface AuditLog {
  ts: string;
  action: string;
  detail: string;
}

export interface GenerateOptions {
  length: number;
  useUpper: boolean;
  useLower: boolean;
  useDigit: boolean;
  useSymbol: boolean;
}
