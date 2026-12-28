/// Import / export logic for Vaulto.
///
/// Supported formats:
///   - Bitwarden CSV  (folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp)
///   - 1Password CSV  (Title,Username,Password,URL,Notes,Tags,OTPAuth)
///
/// No external CSV crate — the parser handles quoted fields (embedded commas,
/// newlines, `""` escaping) and both CRLF and LF line endings.
use crate::entry::Entry;
use crate::vault::normalize_totp;
use serde::{Deserialize, Serialize};

// ── Public types ────────────────────────────────────────────────────────────

/// A single row extracted from an import file, format-agnostic.
/// Manual redacted Debug — rows carry passwords and TOTP secrets.
#[derive(Clone)]
pub struct ImportRow {
    pub title: String,
    pub username: String,
    pub password: String,
    pub url: String,
    pub notes: String,
    pub tags: Vec<String>,
    pub totp_secret: String,
    /// Non-fatal warning about the TOTP field (e.g. unparseable secret).
    /// The row is still imported; this message is surfaced in the error list
    /// without incrementing the skipped counter (N10).
    pub totp_warning: Option<String>,
}

impl std::fmt::Debug for ImportRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportRow")
            .field("title", &self.title)
            .field("username", &self.username)
            .field("password", &"[redacted]")
            .field("url", &self.url)
            .field("tags", &self.tags)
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

/// Summary returned to the frontend after an import.
#[derive(Debug, Serialize, Deserialize)]
pub struct ImportResult {
    pub imported: u32,
    pub skipped: u32,
    pub errors: Vec<String>,
}

// ── CSV primitives ──────────────────────────────────────────────────────────

/// Quote and guard a non-credential field (title, notes, url, tags) against
/// CSV formula injection. Fields beginning with `=`, `+`, `-`, `@`, tab or CR
/// get an apostrophe prefix so spreadsheet apps never execute them as formulas.
fn csv_field(s: &str) -> String {
    let guarded = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{}", s)
    } else {
        s.to_string()
    };
    if guarded.contains(',')
        || guarded.contains('"')
        || guarded.contains('\n')
        || guarded.contains('\r')
    {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

/// Quote a credential field (password, totp_secret, username) for CSV without
/// applying formula-injection guarding. Guarding would corrupt the value on
/// re-import (N5).
fn csv_cred(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Prepend a UTF-8 BOM so Excel opens exported CSVs with correct encoding.
pub fn with_bom(content: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len() + 3);
    out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    out.extend_from_slice(content.as_bytes());
    out
}

/// Strip the formula-injection guard apostrophe that csv_field adds on export.
/// Only strips when the apostrophe precedes an actual formula-trigger char,
/// so plain titles starting with apostrophe are NOT affected (Y11).
fn unguard_field(s: &str) -> String {
    if let Some(rest) = s.strip_prefix('\'') {
        if rest.starts_with(['=', '+', '-', '@', '\t', '\r']) {
            return rest.to_string();
        }
    }
    s.to_string()
}

/// RFC-4180-ish CSV parser.
/// Handles quoted fields with embedded commas / newlines / `""` escaped quotes,
/// CRLF and LF line endings, and an optional UTF-8 BOM.
/// Iterates over chars (not bytes) so non-ASCII UTF-8 is preserved correctly.
/// Quotes are only recognized at field-start to avoid mid-field ambiguity (Y14).
pub fn parse_csv(content: &str) -> Vec<Vec<String>> {
    let content = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    // Y14: a quote only opens a quoted field when it is the first char of the
    // field. A quote appearing mid-field is literal data, not a toggle — the
    // previous parser treated any '"' as a toggle, which desynchronized rows
    // on files containing stray quotes.
    let mut at_field_start = true;
    let mut chars = content.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else if at_field_start && c == '"' {
            in_quotes = true;
            at_field_start = false;
        } else {
            match c {
                ',' => {
                    row.push(std::mem::take(&mut field));
                    at_field_start = true;
                }
                '\r' => { /* skip; \n follows for CRLF */ }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    at_field_start = true;
                }
                _ => {
                    field.push(c);
                    at_field_start = false;
                }
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

// ── Bitwarden CSV ───────────────────────────────────────────────────────────
// folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp

/// Export to Bitwarden CSV. Known limitation (Y13): the Bitwarden header has no
/// tags column, so entry tags are silently dropped on export — they survive
/// only in the 1Password format and in native backups.
pub fn export_bitwarden(entries: &[Entry]) -> String {
    let mut out = String::from(
        "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n",
    );
    for e in entries {
        out.push_str(&format!(
            ",0,login,{},{},{},0,{},{},{},{}\n",
            csv_field(&e.title),
            csv_field(&e.notes),
            csv_field(""),
            csv_field(&e.url),
            csv_cred(&e.username),
            csv_cred(&e.password),
            csv_cred(&e.totp_secret),
        ));
    }
    out
}

pub fn parse_bitwarden(content: &str) -> Vec<Result<ImportRow, String>> {
    let rows = parse_csv(content);
    let mut iter = rows.into_iter();
    let header = match iter.next() {
        Some(h) => h,
        None => return vec![Err("文件为空".into())],
    };
    let col = |name: &str| {
        header
            .iter()
            .position(|h| h.trim().eq_ignore_ascii_case(name))
    };
    let idx_name = col("name");
    let idx_notes = col("notes");
    let idx_uri = col("login_uri");
    let idx_user = col("login_username");
    let idx_pass = col("login_password");
    let idx_type = col("type");
    let idx_totp = col("login_totp");
    // Y15: a missing mandatory column must fail the whole import immediately
    // with a message naming the column, instead of per-row "title empty" skips
    // that hide the real cause.
    if idx_name.is_none() {
        return vec![Err("缺少 name 列，无法识别 Bitwarden CSV 头部".into())];
    }
    // Non-credential fields pass through unguard_field so the export-side
    // formula-injection apostrophe is stripped on re-import (Y11).
    let get = |row: &[String], idx: Option<usize>| -> String {
        let raw = idx
            .and_then(|i| row.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        unguard_field(&raw)
    };
    // Credential fields must NOT be trimmed — leading/trailing spaces in
    // passwords are significant (Y3).
    let get_cred = |row: &[String], idx: Option<usize>| -> String {
        idx.and_then(|i| row.get(i))
            .map(|s| s.trim_end_matches('\r').to_string())
            .unwrap_or_default()
    };
    let mut results = Vec::new();
    for (n, row) in iter.enumerate() {
        if row.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        let entry_type = get(&row, idx_type);
        if !entry_type.is_empty() && !entry_type.eq_ignore_ascii_case("login") {
            results.push(Err(format!(
                "行 {}：跳过非 login 类型（{}）",
                n + 2,
                entry_type
            )));
            continue;
        }
        let title = get(&row, idx_name);
        if title.is_empty() {
            results.push(Err(format!("行 {}：标题为空，跳过", n + 2)));
            continue;
        }
        let totp_raw = get(&row, idx_totp);
        let (totp_secret, totp_warn) = match normalize_totp(&totp_raw) {
            Some(s) => (s, None),
            None => (
                String::new(),
                Some(format!(
                    "行 {}：TOTP 密钥无法识别（既非 otpauth URI 也非 Base32），已忽略该密钥",
                    n + 2
                )),
            ),
        };
        results.push(Ok(ImportRow {
            title,
            username: get_cred(&row, idx_user),
            password: get_cred(&row, idx_pass),
            url: get(&row, idx_uri),
            notes: get(&row, idx_notes),
            tags: vec![],
            totp_secret,
            totp_warning: totp_warn,
        }));
    }
    results
}

// ── 1Password CSV ───────────────────────────────────────────────────────────
// Title,Username,Password,URL,Notes,Tags,OTPAuth   (Tags semicolon-separated)

pub fn export_onepassword(entries: &[Entry]) -> String {
    let mut out = String::from("Title,Username,Password,URL,Notes,Tags,OTPAuth\n");
    for e in entries {
        // Y12: a tag name may itself contain ';'. Doubling every ';' inside a
        // tag (";;") lets the semicolon-separated Tags column round-trip such
        // tags; parse_onepassword reverses the escaping.
        let tags = e
            .tags
            .iter()
            .map(|t| t.replace(';', ";;"))
            .collect::<Vec<_>>()
            .join(";");
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            csv_field(&e.title),
            csv_cred(&e.username),
            csv_cred(&e.password),
            csv_field(&e.url),
            csv_field(&e.notes),
            csv_field(&tags),
            csv_cred(&e.totp_secret),
        ));
    }
    out
}

pub fn parse_onepassword(content: &str) -> Vec<Result<ImportRow, String>> {
    let rows = parse_csv(content);
    let mut iter = rows.into_iter();
    let header = match iter.next() {
        Some(h) => h,
        None => return vec![Err("文件为空".into())],
    };
    let col = |name: &str| {
        header
            .iter()
            .position(|h| h.trim().eq_ignore_ascii_case(name))
    };
    let idx_title = col("title");
    let idx_user = col("username");
    let idx_pass = col("password");
    let idx_url = col("url");
    let idx_notes = col("notes");
    let idx_tags = col("tags");
    let idx_otp = col("otpauth");
    // Y15: fail fast when the mandatory title column is missing.
    if idx_title.is_none() {
        return vec![Err("缺少 Title 列，无法识别 1Password CSV 头部".into())];
    }
    // Y11: strip the export-side formula-guard apostrophe on non-credential
    // fields so export → import round-trips guarded values unchanged.
    let get = |row: &[String], idx: Option<usize>| -> String {
        let raw = idx
            .and_then(|i| row.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        unguard_field(&raw)
    };
    // Credential fields must NOT be trimmed (Y3).
    let get_cred = |row: &[String], idx: Option<usize>| -> String {
        idx.and_then(|i| row.get(i))
            .map(|s| s.trim_end_matches('\r').to_string())
            .unwrap_or_default()
    };
    let mut results = Vec::new();
    for (n, row) in iter.enumerate() {
        if row.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        let title = get(&row, idx_title);
        if title.is_empty() {
            results.push(Err(format!("行 {}：标题为空，跳过", n + 2)));
            continue;
        }
        let tags_raw = get(&row, idx_tags);
        let tags: Vec<String> = {
            // Y12: ";;" inside a segment is an escaped literal ';'.
            let mut parts: Vec<String> = Vec::new();
            let mut cur = String::new();
            let mut ch = tags_raw.chars().peekable();
            while let Some(c) = ch.next() {
                if c == ';' {
                    if ch.peek() == Some(&';') {
                        ch.next();
                        cur.push(';');
                    } else {
                        parts.push(std::mem::take(&mut cur));
                    }
                } else {
                    cur.push(c);
                }
            }
            parts.push(cur);
            let mut seen = std::collections::HashSet::new();
            parts
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && seen.insert(s.clone()))
                .collect()
        };
        let totp_raw = get(&row, idx_otp);
        let (totp_secret, totp_warning) = if totp_raw.is_empty() {
            (String::new(), None)
        } else {
            match normalize_totp(&totp_raw) {
                Some(s) => (s, None),
                None => (
                    String::new(),
                    Some(format!(
                        "行 {}：OTPAuth 内容无法解析出密钥，已忽略该密钥",
                        n + 2
                    )),
                ),
            }
        };
        results.push(Ok(ImportRow {
            title,
            username: get_cred(&row, idx_user),
            password: get_cred(&row, idx_pass),
            url: get(&row, idx_url),
            notes: get(&row, idx_notes),
            tags,
            totp_secret,
            totp_warning,
        }));
    }
    results
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::EntryKind;

    fn entry(title: &str, username: &str, password: &str) -> Entry {
        Entry {
            id: "1".into(),
            title: title.into(),
            kind: EntryKind::Login,
            username: username.into(),
            password: password.into(),
            url: "https://example.com".into(),
            totp_secret: String::new(),
            notes: "note".into(),
            tags: vec![],
            created_at: "unix:0".into(),
            updated_at: "unix:0".into(),
        }
    }

    #[test]
    fn csv_parse_crlf() {
        let rows = parse_csv("a,b\r\n1,2\r\n");
        assert_eq!(rows, vec![vec!["a", "b"], vec!["1", "2"]]);
    }

    #[test]
    fn csv_parse_quoted_newline_and_comma() {
        let rows = parse_csv("title,notes\nT,\"a,b\nline2\"\n");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][1], "a,b\nline2");
    }

    #[test]
    fn csv_parse_bom_stripped() {
        let rows = parse_csv("\u{FEFF}a,b\n");
        assert_eq!(rows[0][0], "a");
    }

    #[test]
    fn bitwarden_roundtrip_simple() {
        let csv = export_bitwarden(&[entry("GitHub", "user@example.com", "secret123")]);
        let rows = parse_bitwarden(&csv);
        assert_eq!(rows.len(), 1);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.title, "GitHub");
        assert_eq!(row.username, "user@example.com");
        assert_eq!(row.password, "secret123");
        assert_eq!(row.url, "https://example.com");
        assert_eq!(row.notes, "note");
    }

    #[test]
    fn bitwarden_roundtrip_special_chars() {
        let csv = export_bitwarden(&[entry("My, \"Big\" Title", "user", "pa$$,word\"!")]);
        let rows = parse_bitwarden(&csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.title, "My, \"Big\" Title");
        assert_eq!(row.password, "pa$$,word\"!");
    }

    #[test]
    fn roundtrip_chinese_text() {
        let csv = export_bitwarden(&[entry("知乎", "用户@example.com", "密码123！")]);
        let rows = parse_bitwarden(&csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.title, "知乎");
        assert_eq!(row.username, "用户@example.com");
        assert_eq!(row.password, "密码123！");
    }

    #[test]
    fn bitwarden_roundtrip_totp() {
        let mut e = entry("GitHub", "u", "pw");
        e.totp_secret = "JBSWY3DPEHPK3PXP".into();
        let csv = export_bitwarden(&[e]);
        let rows = parse_bitwarden(&csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.totp_secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn bitwarden_import_parses_otpauth_uri() {
        let csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n,,login,Acme,.,,0,https://acme.com,u,p,otpauth://totp/Acme:u?secret=JBSWY3DPEHPK3PXP&issuer=Acme\n";
        let rows = parse_bitwarden(csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.totp_secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn bitwarden_import_lowercases_spaces_normalized() {
        let csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n,,login,Acme,.,,0,,u,p,jbsw y3dp-ehpk3pxp\n";
        let rows = parse_bitwarden(csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.totp_secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn onepassword_roundtrip_totp() {
        let mut e = entry("GitHub", "u", "pw");
        e.totp_secret = "JBSWY3DPEHPK3PXP".into();
        let csv = export_onepassword(&[e]);
        let rows = parse_onepassword(&csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.totp_secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn onepassword_import_parses_otpauth_uri() {
        let csv = "Title,Username,Password,URL,Notes,Tags,OTPAuth\nAcme,u,p,,,work,otpauth://totp/Acme:u?secret=JBSWY3DPEHPK3PXP\n";
        let rows = parse_onepassword(csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.totp_secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn export_formula_injection_guarded() {
        let mut e = entry("=SUM(A1:A2)", "u", "@cmd");
        e.notes = "+note".into();
        let csv = export_bitwarden(&[e]);
        // Non-credential fields (title, notes) get the apostrophe-prefix guard.
        assert!(csv.contains("'=SUM(A1:A2)"), "title should be guarded");
        assert!(csv.contains("'+note"), "notes should be guarded");
        // Credential fields (password) must round-trip unchanged (N5).
        assert!(!csv.contains("'@cmd"), "password must not be guarded");
        assert!(csv.contains("@cmd"), "password must round-trip unchanged");
    }

    #[test]
    fn password_with_formula_chars_roundtrips() {
        // N5: passwords starting with formula characters must survive
        // export → import unchanged (previously became '-abc etc.).
        // Note: tab is a formula-guard trigger in csv_field but not in
        // csv_cred, so passwords with tabs roundtrip correctly. Tab-only
        // passwords cannot be verified here because CSV trim strips them.
        for pw in ["-abc123", "=cmd()", "+plus", "@at"] {
            let csv = export_bitwarden(&[entry("T", "u", pw)]);
            let rows = parse_bitwarden(&csv);
            let row = rows[0].as_ref().unwrap();
            assert_eq!(row.password, pw, "roundtrip failed for {pw:?}");
        }
        for pw in ["-abc123", "=cmd()", "+plus", "@at"] {
            let csv = export_onepassword(&[entry("T", "u", pw)]);
            let rows = parse_onepassword(&csv);
            let row = rows[0].as_ref().unwrap();
            assert_eq!(row.password, pw, "1P roundtrip failed for {pw:?}");
        }
    }

    #[test]
    fn totp_unparseable_row_imported_once_with_warning() {
        // N10: a row with an invalid TOTP value yields exactly ONE result,
        // the row itself, with totp_warning set (no double-count).
        let csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n,,login,Acme,.,,0,https://acme.com,u,p,not!base32!!\n";
        let rows = parse_bitwarden(csv);
        assert_eq!(rows.len(), 1, "one row in → one result out");
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.totp_secret, "");
        assert!(
            row.totp_warning.is_some(),
            "warning must be attached to the row"
        );
    }

    #[test]
    fn bom_prepended_on_export_bytes() {
        let bytes = with_bom("a,b\n");
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        assert_eq!(&bytes[3..], b"a,b\n");
    }

    #[test]
    fn importrow_debug_redacts_password() {
        let row = ImportRow {
            title: "T".into(),
            username: "u".into(),
            password: "supersecret".into(),
            url: String::new(),
            notes: String::new(),
            tags: vec![],
            totp_secret: "JBSWY3DPEHPK3PXP".into(),
            totp_warning: None,
        };
        let dbg = format!("{row:?}");
        assert!(!dbg.contains("supersecret"));
        assert!(!dbg.contains("JBSWY3DPEHPK3PXP"));
        assert!(dbg.contains("[redacted]"));
    }

    #[test]
    fn onepassword_import_dedupes_tags() {
        let csv = "Title,Username,Password,URL,Notes,Tags,OTPAuth\nT,u,p,,,\"work;work;home\",\n";
        let rows = parse_onepassword(csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.tags, vec!["work", "home"]);
    }

    #[test]
    fn onepassword_roundtrip_with_tags() {
        let mut e = entry("Netflix", "me@example.com", "pw");
        e.tags = vec!["streaming".into(), "home".into()];
        let csv = export_onepassword(&[e]);
        let rows = parse_onepassword(&csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.title, "Netflix");
        assert_eq!(row.tags, vec!["streaming", "home"]);
    }

    #[test]
    fn bitwarden_skips_non_login_type() {
        let csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n,,card,My Card,,,,,,,\n,,login,Ok,,,,,,,\n";
        let rows = parse_bitwarden(csv);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].is_err());
        assert_eq!(rows[1].as_ref().unwrap().title, "Ok");
    }

    #[test]
    fn empty_title_skipped() {
        let csv =
            "Title,Username,Password,URL,Notes,Tags,OTPAuth\n,User,pw,,,,\nGood,User,pw,,,,\n";
        let rows = parse_onepassword(csv);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].is_err());
        assert_eq!(rows[1].as_ref().unwrap().title, "Good");
    }

    #[test]
    fn empty_file_errors() {
        assert_eq!(parse_bitwarden("").len(), 1);
        assert_eq!(parse_onepassword("").len(), 1);
        assert!(parse_bitwarden("")[0].is_err());
    }

    #[test]
    fn password_spaces_preserved_on_import() {
        // Y3: leading/trailing spaces in passwords must not be trimmed.
        let csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n,,login,Test,.,,0,,u,  spaced  ,\n";
        let rows = parse_bitwarden(csv);
        assert_eq!(rows[0].as_ref().unwrap().password, "  spaced  ");

        let csv1p = "Title,Username,Password,URL,Notes,Tags,OTPAuth\nTest,u,  spaced  ,,,, \n";
        let rows1p = parse_onepassword(csv1p);
        assert_eq!(rows1p[0].as_ref().unwrap().password, "  spaced  ");
    }

    #[test]
    fn password_spaces_roundtrip() {
        // Export then import must preserve passwords with leading/trailing spaces.
        let pw = "  abc123!  ";
        let bw = export_bitwarden(&[entry("T", "u", pw)]);
        let row = parse_bitwarden(&bw)[0].as_ref().unwrap().clone();
        assert_eq!(row.password, pw, "bitwarden roundtrip failed");

        let op = export_onepassword(&[entry("T", "u", pw)]);
        let row1p = parse_onepassword(&op)[0].as_ref().unwrap().clone();
        assert_eq!(row1p.password, pw, "1password roundtrip failed");
    }

    #[test]
    fn unguard_field_strips_injection_prefix() {
        // Y11: export adds apostrophe for formula triggers; re-import strips it.
        assert_eq!(unguard_field("'=SUM(A1)"), "=SUM(A1)");
        assert_eq!(unguard_field("'+plus"), "+plus");
        assert_eq!(unguard_field("'-minus"), "-minus");
        assert_eq!(unguard_field("'@at"), "@at");
        // Plain apostrophe-prefixed title must NOT be stripped.
        assert_eq!(unguard_field("'ordinary"), "'ordinary");
        // No apostrophe — passthrough.
        assert_eq!(unguard_field("normal"), "normal");
    }

    #[test]
    fn bitwarden_title_roundtrip_guarded_chars() {
        // Y11: title starting with '=' survives export→import unchanged.
        for title in ["=SUM(1)", "+plus", "-minus", "@at"] {
            let csv = export_bitwarden(&[entry(title, "u", "pw")]);
            let rows = parse_bitwarden(&csv);
            let row = rows[0].as_ref().unwrap();
            assert_eq!(
                row.title, title,
                "bitwarden title roundtrip failed for {title:?}"
            );
        }
    }

    #[test]
    fn onepassword_title_roundtrip_guarded_chars() {
        // Y11: same for 1Password format.
        for title in ["=SUM(1)", "+plus", "-minus", "@at"] {
            let csv = export_onepassword(&[entry(title, "u", "pw")]);
            let rows = parse_onepassword(&csv);
            let row = rows[0].as_ref().unwrap();
            assert_eq!(row.title, title, "1P title roundtrip failed for {title:?}");
        }
    }

    #[test]
    fn onepassword_tags_with_semicolons_roundtrip() {
        // Y12: tags whose names contain ';' must survive export→import.
        let mut e = entry("T", "u", "pw");
        e.tags = vec!["a;b".into(), "c".into()];
        let csv = export_onepassword(&[e]);
        let rows = parse_onepassword(&csv);
        let row = rows[0].as_ref().unwrap();
        assert_eq!(row.tags, vec!["a;b", "c"]);
    }

    #[test]
    fn csv_parse_field_start_quote_only() {
        // Y14: a quote mid-field must be treated as literal data, not a toggle.
        let rows = parse_csv("a,b\"c,d\n");
        assert_eq!(rows[0], vec!["a", "b\"c", "d"]);
    }

    #[test]
    fn bitwarden_missing_name_column_errors() {
        // Y15: a CSV missing the mandatory 'name' column must fail fast.
        let csv = "folder,favorite,type,notes,login_username,login_password\n,,login,note,u,pw\n";
        let rows = parse_bitwarden(csv);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].is_err());
        let msg = rows[0].as_ref().unwrap_err();
        assert!(
            msg.contains("name"),
            "error must mention the missing column: {msg}"
        );
    }

    #[test]
    fn onepassword_missing_title_column_errors() {
        // Y15: same for the 1Password format.
        let csv = "Username,Password,URL,Notes,Tags,OTPAuth\nu,pw,,,, \n";
        let rows = parse_onepassword(csv);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].is_err());
        let msg = rows[0].as_ref().unwrap_err();
        assert!(
            msg.contains("Title") || msg.contains("title"),
            "error must mention the missing column: {msg}"
        );
    }
}
