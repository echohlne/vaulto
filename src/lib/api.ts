// Central invoke wrapper for all Vaulto Tauri commands.
import { invoke } from "@tauri-apps/api/core";

export interface EntryMeta {
  id: string;
  title: string;
  username: string;
  url: string;
  notes: string;
  created_at: string;
  updated_at: string;
}

export interface EntryInput {
  title: string;
  username: string;
  password: string;
  url: string;
  notes: string;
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
};

export interface GenerateOptions {
  length: number;
  useUpper: boolean;
  useLower: boolean;
  useDigit: boolean;
  useSymbol: boolean;
}
