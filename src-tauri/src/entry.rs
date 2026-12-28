use serde::{Deserialize, Serialize};

/// Canonical audit action codes. Single source of truth: commands log with
/// these constants, and `label()` supplies the user-facing (Chinese) label
/// that is persisted alongside each event so the frontend never has to keep
/// a parallel mapping table in sync.
pub mod audit {
    pub const VAULT_CREATED: &str = "vault_created";
    pub const UNLOCKED: &str = "unlocked";
    pub const LOCKED: &str = "locked";
    pub const AUTO_LOCKED: &str = "auto_locked";
    pub const ENTRY_ADDED: &str = "entry_added";
    pub const ENTRY_UPDATED: &str = "entry_updated";
    pub const ENTRY_DELETED: &str = "entry_deleted";
    pub const PASSWORD_COPIED: &str = "password_copied";
    pub const USERNAME_COPIED: &str = "username_copied";
    pub const TOTP_COPIED: &str = "totp_copied";
    pub const MASTER_PASSWORD_CHANGED: &str = "master_password_changed";
    pub const TAG_RENAMED: &str = "tag_renamed";
    pub const TAG_DELETED: &str = "tag_deleted";
    pub const EXPORTED: &str = "exported";
    pub const IMPORTED: &str = "imported";
    pub const BACKUP_CREATED: &str = "backup_created";
    pub const NATIVE_EXPORTED: &str = "native_exported";
    pub const NATIVE_IMPORTED: &str = "native_imported";
    pub const BAK_RESTORED: &str = "bak_restored";

    /// User-facing label for an action code; unknown codes fall back to the
    /// raw code so new actions stay visible even before a label is added.
    pub fn label(action: &str) -> String {
        let s = match action {
            VAULT_CREATED => "创建密码库",
            UNLOCKED => "解锁",
            LOCKED => "手动锁定",
            AUTO_LOCKED => "自动锁定",
            ENTRY_ADDED => "新增条目",
            ENTRY_UPDATED => "编辑条目",
            ENTRY_DELETED => "删除条目",
            PASSWORD_COPIED => "复制密码",
            USERNAME_COPIED => "复制用户名",
            TOTP_COPIED => "复制 TOTP 密钥",
            MASTER_PASSWORD_CHANGED => "修改主密码",
            TAG_RENAMED => "重命名标签",
            TAG_DELETED => "删除标签",
            EXPORTED => "导出条目",
            IMPORTED => "导入条目",
            BACKUP_CREATED => "自动备份",
            NATIVE_EXPORTED => "导出加密备份",
            NATIVE_IMPORTED => "导入加密备份",
            BAK_RESTORED => "从备份恢复",
            _ => return action.to_string(),
        };
        s.to_string()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn every_const_has_a_distinct_label() {
            let codes = [
                VAULT_CREATED,
                UNLOCKED,
                LOCKED,
                AUTO_LOCKED,
                ENTRY_ADDED,
                ENTRY_UPDATED,
                ENTRY_DELETED,
                PASSWORD_COPIED,
                USERNAME_COPIED,
                TOTP_COPIED,
                MASTER_PASSWORD_CHANGED,
                TAG_RENAMED,
                TAG_DELETED,
                EXPORTED,
                IMPORTED,
                BACKUP_CREATED,
                NATIVE_EXPORTED,
                NATIVE_IMPORTED,
                BAK_RESTORED,
            ];
            let mut labels: Vec<String> = codes.iter().map(|c| label(c)).collect();
            labels.sort();
            labels.dedup();
            assert_eq!(labels.len(), codes.len(), "labels must be unique");
        }

        #[test]
        fn unknown_code_falls_back_to_raw() {
            assert_eq!(label("something_new"), "something_new");
        }
    }
}

/// A single audit log entry stored inside the encrypted vault file.
#[derive(Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub ts: String,
    pub action: String,
    pub detail: String,
    #[serde(default)]
    pub label: String,
}

impl std::fmt::Debug for AuditEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuditEvent")
            .field("ts", &self.ts)
            .field("action", &self.action)
            .field("label", &self.label)
            // detail intentionally omitted — may contain entry titles
            .finish()
    }
}

impl AuditEvent {
    /// Build an event with the canonical label for `action`.
    pub fn new(ts: String, action: &str, detail: String) -> Self {
        Self {
            ts,
            action: action.to_string(),
            detail,
            label: audit::label(action),
        }
    }
}

/// Entry kind. New variants may be added in future versions;
/// unknown variants round-trip safely as `Unknown` via `#[serde(other)]`.
#[derive(Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    #[default]
    Login,
    #[serde(other)]
    Unknown,
}

impl std::fmt::Debug for EntryKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EntryKind::Login => write!(f, "Login"),
            EntryKind::Unknown => write!(f, "Unknown"),
        }
    }
}

/// Full entry — stored encrypted. `Debug` redacts sensitive fields.
#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: EntryKind,
    pub username: String,
    pub password: String,
    pub url: String,
    /// TOTP secret (RFC 4648 base32 seed, empty = none).
    #[serde(default)]
    pub totp_secret: String,
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("kind", &self.kind)
            .field("username", &self.username)
            .field("password", &"[redacted]")
            .field(
                "totp_secret",
                &if self.totp_secret.is_empty() {
                    "[none]"
                } else {
                    "[redacted]"
                },
            )
            .field("tags", &self.tags)
            .finish()
    }
}

/// Metadata returned to the frontend — password excluded, TOTP exposed as bool.
#[derive(Clone, Serialize, Deserialize)]
pub struct EntryMeta {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: EntryKind,
    pub username: String,
    pub url: String,
    /// True when the entry has a TOTP secret; the secret itself is never sent
    /// in the list response (use get_totp_secret for the actual value).
    pub has_totp: bool,
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl std::fmt::Debug for EntryMeta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntryMeta")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("kind", &self.kind)
            .field("username", &self.username)
            .field("has_totp", &self.has_totp)
            .finish()
    }
}

impl From<&Entry> for EntryMeta {
    fn from(e: &Entry) -> Self {
        EntryMeta {
            id: e.id.clone(),
            title: e.title.clone(),
            kind: e.kind.clone(),
            username: e.username.clone(),
            url: e.url.clone(),
            has_totp: !e.totp_secret.is_empty(),
            notes: e.notes.clone(),
            tags: e.tags.clone(),
            created_at: e.created_at.clone(),
            updated_at: e.updated_at.clone(),
        }
    }
}

/// Input from the frontend for add/update. `Debug` redacts sensitive fields.
#[derive(Clone, Serialize, Deserialize)]
pub struct EntryInput {
    pub title: String,
    #[serde(default)]
    pub kind: EntryKind,
    pub username: String,
    pub password: String,
    pub url: String,
    #[serde(default)]
    pub totp_secret: String,
    /// When true, erase the existing TOTP secret on update.
    /// Replaces the `"__CLEAR__"` magic string (N12).
    #[serde(default)]
    pub clear_totp: bool,
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl std::fmt::Debug for EntryInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntryInput")
            .field("title", &self.title)
            .field("kind", &self.kind)
            .field("username", &self.username)
            .field("password", &"[redacted]")
            .field(
                "totp_secret",
                &if self.totp_secret.is_empty() {
                    "[none]"
                } else {
                    "[redacted]"
                },
            )
            .finish()
    }
}
