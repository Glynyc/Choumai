//! The connected VNDB account (Phase 3b): what's stored where.
//!
//! - The token: only in the system keyring (`secrets`), or in memory without one.
//! - User ID, username, permissions and the last import time: the settings table
//!   (backend-only keys). None of these are secret.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::sync::AuthInfo;
use crate::db::settings;
use crate::error::AppResult;
use crate::secrets::{Secrets, Storage, Token};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub connected: bool,
    pub user_id: Option<String>,
    pub username: Option<String>,
    pub permissions: Vec<String>,
    pub storage: Storage,
    pub last_import: Option<String>,
}

/// Saves a verified token (keyring) and the account details (settings).
pub fn remember(c: &Connection, secrets: &Secrets, token: Token, auth: &AuthInfo) -> AppResult<Storage> {
    remember_own(c, &auth.id, &auth.username)?;
    settings::set_internal(c, "vndb_user_id", Some(&auth.id))?;
    settings::set_internal(c, "vndb_username", Some(&auth.username))?;
    settings::set_internal(c, "vndb_permissions", Some(&auth.permissions.join(",")))?;
    Ok(secrets.save(token))
}

pub fn forget(c: &Connection, secrets: &Secrets) -> AppResult<Option<String>> {
    for k in ["vndb_user_id", "vndb_username", "vndb_permissions"] {
        settings::set_internal(c, k, None)?;
    }
    Ok(secrets.clear().err())
}

/// Every VNDB account this library has been connected to, kept after disconnecting (it isn't
/// secret), so Friends can refuse adding yourself even with no token connected.
const OWN_ACCOUNTS: &str = "vndb_own_accounts";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnAccount {
    pub id: String,
    pub username: String,
}

/// The accounts in `vndb_own_accounts` plus the connected one.
pub fn own_accounts(c: &Connection) -> AppResult<Vec<OwnAccount>> {
    let s = settings::all(c)?;
    let mut out: Vec<OwnAccount> = s.get(OWN_ACCOUNTS).and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default();
    if let (Some(id), Some(username)) = (s.get("vndb_user_id"), s.get("vndb_username")) {
        if !out.iter().any(|a| &a.id == id) {
            out.push(OwnAccount { id: id.clone(), username: username.clone() });
        }
    }
    Ok(out)
}

/// Records (or renames) one of my accounts.
pub fn remember_own(c: &Connection, id: &str, username: &str) -> AppResult<()> {
    let mut list: Vec<OwnAccount> = settings::all(c)?.get(OWN_ACCOUNTS).and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default();
    list.retain(|a| a.id != id);
    list.push(OwnAccount { id: id.into(), username: username.into() });
    settings::set_internal(c, OWN_ACCOUNTS, Some(&serde_json::to_string(&list)?))
}

/// Whether a user ID (`u123`) or username is one of mine. Usernames compare ignoring case
/// (VNDB usernames are case-insensitive).
pub fn is_own(own: &[OwnAccount], id_or_name: &str) -> bool {
    let q = id_or_name.trim();
    own.iter().any(|a| a.id.eq_ignore_ascii_case(q) || a.username.eq_ignore_ascii_case(q))
}

/// `has_token` comes from `Secrets::token()` (which may block on the keyring).
pub fn describe(c: &Connection, secrets: &Secrets, has_token: bool) -> AppResult<Account> {
    let s = settings::all(c)?;
    let get = |k: &str| s.get(k).filter(|v| !v.is_empty()).cloned();
    Ok(Account {
        connected: has_token && get("vndb_user_id").is_some(),
        user_id: get("vndb_user_id"),
        username: get("vndb_username"),
        permissions: get("vndb_permissions").map(|p| p.split(',').map(String::from).collect()).unwrap_or_default(),
        storage: secrets.storage(),
        last_import: get("vndb_last_import"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::secrets::Memory;

    const RAW: &str = "zyxw-vutsr-qponm-lkji-hgfed-cba98-7654";

    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, out);
            } else {
                out.push(p);
            }
        }
    }

    #[test]
    fn the_token_never_reaches_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let secrets = Secrets::new(Box::new(Memory::default()));
        let auth = AuthInfo { id: "u90001".into(), username: "demo-reader".into(), permissions: vec!["listread".into()] };
        let token = Token::parse(RAW).unwrap();
        let storage = db.with(|c| remember(c, &secrets, token.clone(), &auth)).unwrap();
        assert_eq!(storage.kind, "keyring");
        let acc = db.with(|c| describe(c, &secrets, secrets.token().is_some())).unwrap();
        assert!(acc.connected);
        assert_eq!(acc.username.as_deref(), Some("demo-reader"));
        // Nothing serialisable about the account carries it either.
        assert!(!serde_json::to_string(&acc).unwrap().contains(RAW));
        assert!(!format!("{acc:?} {token:?}").contains(RAW));
        db.with(|c| {
            c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
            Ok(())
        })
        .unwrap();

        let mut all = vec![];
        files(dir.path(), &mut all);
        assert!(!all.is_empty());
        for f in &all {
            let bytes = std::fs::read(f).unwrap();
            assert!(!bytes.windows(RAW.len()).any(|w| w == RAW.as_bytes()), "token found in {}", f.display());
        }

        db.with(|c| forget(c, &secrets)).unwrap();
        let acc = db.with(|c| describe(c, &secrets, secrets.token().is_some())).unwrap();
        assert!(!acc.connected && acc.user_id.is_none());
        // The account is still known as mine after disconnecting.
        let own = db.with(|c| own_accounts(c)).unwrap();
        assert!(is_own(&own, "u90001") && is_own(&own, "Demo-Reader") && !is_own(&own, "u9000"));
    }
}
