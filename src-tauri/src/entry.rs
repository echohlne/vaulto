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
    pub const MASTER_PASSWORD_CHANGED: &str = "master_password_changed";
    pub const TAG_RENAMED: &str = "tag_renamed";
    pub const TAG_DELETED: &str = "tag_deleted";
    pub const EXPORTED: &str = "exported";
    pub const IMPORTED: &str = "imported";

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
            MASTER_PASSWORD_CHANGED => "修改主密码",
            TAG_RENAMED => "重命名标签",
            TAG_DELETED => "删除标签",
            EXPORTED => "导出条目",
            IMPORTED => "导入条目",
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
                MASTER_PASSWORD_CHANGED,
                TAG_RENAMED,
                TAG_DELETED,
                EXPORTED,
                IMPORTED,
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
/// `ts` uses the `unix:<secs>` epoch format shared with Entry timestamps.
/// `detail` must never contain passwords. `label` is filled from audit::label
/// at write time so the frontend renders it without a local mapping.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub ts: String,
    pub action: String,
    pub detail: String,
    #[serde(default)]
    pub label: String,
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
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Login,
    #[serde(other)]
    Unknown,
}

impl Default for EntryKind {
    fn default() -> Self {
        EntryKind::Login
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: EntryKind,
    // Login fields (always present for Login kind)
    pub username: String,
    pub password: String,
    pub url: String,
    // TOTP secret (RFC 4648 base32 seed, empty = none)
    #[serde(default)]
    pub totp_secret: String,
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Metadata returned to the frontend — password field excluded.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryMeta {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: EntryKind,
    pub username: String,
    pub url: String,
    #[serde(default)]
    pub totp_secret: String,
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<&Entry> for EntryMeta {
    fn from(e: &Entry) -> Self {
        EntryMeta {
            id: e.id.clone(),
            title: e.title.clone(),
            kind: e.kind.clone(),
            username: e.username.clone(),
            url: e.url.clone(),
            totp_secret: e.totp_secret.clone(),
            notes: e.notes.clone(),
            tags: e.tags.clone(),
            created_at: e.created_at.clone(),
            updated_at: e.updated_at.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryInput {
    pub title: String,
    #[serde(default)]
    pub kind: EntryKind,
    pub username: String,
    pub password: String,
    pub url: String,
    #[serde(default)]
    pub totp_secret: String,
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
}
