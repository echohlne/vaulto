// error.rs — serializable command-layer error with a machine-readable code.
//
// The frontend receives the serialized form `{ code, message }` as the invoke
// rejection payload, so it maps behavior off `code` instead of scraping the
// message string with regexes.
use serde::{Serialize, Serializer};

use crate::vault::VaultError;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("密码库未解锁，请先解锁")]
    Locked,
    #[error("条目不存在")]
    EntryNotFound,
    /// Message includes remaining-attempt context when available.
    #[error("{0}")]
    WrongPassword(String),
    #[error("{0}")]
    Throttled(String),
    #[error("密码库文件损坏：{0}")]
    Corrupted(String),
    #[error("文件读写错误：{0}")]
    Io(String),
    #[error("{0}")]
    Invalid(String),
    #[error("目标文件已存在")]
    FileExists,
    #[error("{0}")]
    Other(String),
}

impl AppError {
    fn code(&self) -> &'static str {
        match self {
            AppError::Locked => "locked",
            AppError::EntryNotFound => "entry_not_found",
            AppError::WrongPassword(_) => "wrong_password",
            AppError::Throttled(_) => "throttled",
            AppError::Corrupted(_) => "corrupted",
            AppError::Io(_) => "io",
            AppError::Invalid(_) => "invalid",
            AppError::FileExists => "file_exists",
            AppError::Other(_) => "other",
        }
    }
}

/// Serialize as `{ code, message }` so the frontend can branch on `code`.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            code: &'a str,
            message: String,
        }
        Wire {
            code: self.code(),
            message: self.to_string(),
        }
        .serialize(serializer)
    }
}

impl From<VaultError> for AppError {
    fn from(e: VaultError) -> Self {
        match e {
            VaultError::WrongPassword => AppError::WrongPassword("主密码错误".into()),
            VaultError::NotFound => AppError::EntryNotFound,
            VaultError::Invalid(msg) => AppError::Invalid(msg),
            VaultError::Corrupted(msg) => AppError::Corrupted(msg),
            VaultError::Io(msg) => AppError::Io(msg),
            VaultError::Parse(msg) => AppError::Corrupted(format!("数据解析失败：{msg}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_code_and_message() {
        let json = serde_json::to_string(&AppError::Locked).unwrap();
        assert!(json.contains("\"code\":\"locked\""), "json: {json}");
        assert!(json.contains("密码库未解锁"), "json: {json}");
    }

    #[test]
    fn vault_error_maps_to_codes() {
        assert!(matches!(
            AppError::from(VaultError::WrongPassword),
            AppError::WrongPassword(_)
        ));
        assert!(matches!(
            AppError::from(VaultError::NotFound),
            AppError::EntryNotFound
        ));
    }
}
