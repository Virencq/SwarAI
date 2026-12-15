use rusqlite::Connection;
use std::{path::Path, time::Duration};

const MIGRATION: &str = include_str!("../migrations/0001_identity.sql");

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    initialize(&db)?;
    Ok(db)
}

fn initialize(db: &Connection) -> rusqlite::Result<()> {
    db.busy_timeout(Duration::from_secs(5))?;
    db.pragma_update(None, "foreign_keys", true)?;
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    match version {
        0 => { db.execute_batch(MIGRATION)?; db.execute_batch(include_str!("../migrations/0002_verification.sql"))?; },
        1 => db.execute_batch(include_str!("../migrations/0002_verification.sql"))?,
        2 | 3 => (),
        _ => return Err(rusqlite::Error::InvalidQuery),
    }
    if version < 3 { db.execute_batch(include_str!("../migrations/0003_voice_settings.sql"))?; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_and_foreign_keys() {
        let db = Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        initialize(&db).unwrap();
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, 3);
        assert!(db.execute("INSERT INTO memberships VALUES ('missing','missing','owner')", []).is_err());
    }
    #[test]
    fn rejects_future_schema() {
        let db = Connection::open_in_memory().unwrap();
        db.pragma_update(None, "user_version", 99).unwrap();
        assert!(initialize(&db).is_err());
    }
}

use argon2::{Argon2, PasswordHasher, PasswordVerifier, password_hash::{PasswordHash, SaltString}};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};

pub fn hash_password(password: &str) -> Result<String, &'static str> {
    if password.chars().count() < 12 || password.len() > 1024 {
        return Err("Password must contain at least 12 characters and at most 1024 bytes");
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default().hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string()).map_err(|_| "Password hashing failed")
}

pub fn verify_password(password: &str, encoded: &str) -> bool {
    if password.len() > 1024 { return false; }
    PasswordHash::new(encoded).ok().is_some_and(|hash|
        Argon2::default().verify_password(password.as_bytes(), &hash).is_ok())
}

pub fn new_token() -> Result<String, &'static str> {
    let mut bytes = [0u8; 32];
    OsRng.try_fill_bytes(&mut bytes).map_err(|_| "Secure randomness unavailable")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn token_digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

#[cfg(test)]
mod credential_tests {
    use super::*;
    #[test]
    fn password_roundtrip() {
        let password = "a long test password";
        let a = hash_password(password).unwrap();
        let b = hash_password(password).unwrap();
        assert_ne!(a,b);
        assert!(a.starts_with("$argon2id$"));
        assert!(verify_password(password,&a));
        assert!(!verify_password("wrong password",&a));
        assert!(hash_password("short").is_err());
    }
    #[test]
    fn token_roundtrip() {
        let a = new_token().unwrap();
        let b = new_token().unwrap();
        assert_eq!(a.len(),64);
        assert_ne!(a,b);
        assert_ne!(token_digest(&a),token_digest(&b));
    }
}

#[derive(Debug)]
pub enum RegistrationError {
    InvalidInput,
    Credentials,
    Database(rusqlite::Error),
}
impl From<rusqlite::Error> for RegistrationError {
    fn from(error: rusqlite::Error) -> Self { Self::Database(error) }
}

#[derive(serde::Serialize)]
pub struct RegisteredAccount {
    pub user_id: String,
    pub organization_id: String,
}

pub fn register(db: &mut Connection, email: &str, password: &str, organization: &str) -> Result<RegisteredAccount, RegistrationError> {
    let email = email.trim().to_ascii_lowercase();
    let organization = organization.trim();
    let valid_email = email.split_once('@').is_some_and(|(local, domain)|
        !local.is_empty() && !domain.is_empty() && domain.contains('.') && !domain.contains('@'));
    if !valid_email || email.len() > 254 || !email.is_ascii() ||
        email.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control()) ||
        organization.is_empty() || organization.len() > 200 || organization.chars().any(char::is_control) {
        return Err(RegistrationError::InvalidInput);
    }
    let password_hash = hash_password(password).map_err(|_| RegistrationError::Credentials)?;
    let user_id = new_token().map_err(|_| RegistrationError::Credentials)?;
    let organization_id = new_token().map_err(|_| RegistrationError::Credentials)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| RegistrationError::Credentials)?.as_secs() as i64;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute("INSERT INTO users (id,email_normalized,password_hash,created_at) VALUES (?1,?2,?3,?4)",
        rusqlite::params![user_id,email,password_hash,now])?;
    tx.execute("INSERT INTO organizations (id,name,created_at) VALUES (?1,?2,?3)",
        rusqlite::params![organization_id,organization,now])?;
    tx.execute("INSERT INTO memberships (organization_id,user_id,role) VALUES (?1,?2,'owner')",
        rusqlite::params![organization_id,user_id])?;
    tx.commit()?;
    Ok(RegisteredAccount { user_id, organization_id })
}

#[cfg(test)]
mod registration_tests {
    use super::*;
    #[test]
    fn registration_is_atomic_and_not_privileged() {
        let mut db = Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        let account = register(&mut db," Owner@example.com ","a long test password","Example").unwrap();
        let role: String = db.query_row("SELECT role FROM memberships WHERE user_id=?1 AND organization_id=?2",
            rusqlite::params![account.user_id,account.organization_id], |r| r.get(0)).unwrap();
        assert_eq!(role,"owner");
        assert!(register(&mut db,"owner@example.com","another long password","Duplicate").is_err());
        for table in ["users","organizations","memberships"] {
            let count: i64 = db.query_row(&format!("SELECT count(*) FROM {table}"),[],|r| r.get(0)).unwrap();
            assert_eq!(count,1);
        }
        let admins: i64 = db.query_row("SELECT count(*) FROM platform_admins",[],|r| r.get(0)).unwrap();
        assert_eq!(admins,0);
    }
}

use rusqlite::OptionalExtension;

fn unix_now() -> rusqlite::Result<i64> {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64).map_err(|_| rusqlite::Error::InvalidQuery)
}

pub fn login(db: &Connection, email: &str, password: &str) -> rusqlite::Result<Option<String>> {
    if email.len() > 254 || password.len() > 1024 { return Ok(None); }
    let account: Option<(String,String,Option<i64>,Option<i64>)> = db.query_row(
        "SELECT id,password_hash,email_verified_at,disabled_at FROM users WHERE email_normalized=?1",
        [email.trim().to_ascii_lowercase()], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))
    ).optional()?;
    let Some((id,hash,verified,disabled)) = account else { return Ok(None); };
    if !verify_password(password,&hash) || verified.is_none() || disabled.is_some() { return Ok(None); }
    let token = new_token().map_err(|_| rusqlite::Error::InvalidQuery)?;
    let digest = token_digest(&token);
    let now = unix_now()?;
    let inserted = db.execute(
        "INSERT INTO sessions(token_hash,user_id,created_at,expires_at) SELECT ?1,id,?2,?3 FROM users WHERE id=?4 AND disabled_at IS NULL AND email_verified_at IS NOT NULL",
        rusqlite::params![digest.as_slice(),now,now+43200,id])?;
    Ok((inserted == 1).then_some(token))
}

pub fn session_user(db: &Connection, token: &str) -> rusqlite::Result<Option<String>> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) { return Ok(None); }
    let digest = token_digest(token);
    db.query_row(
        "SELECT u.id FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.token_hash=?1 AND s.revoked_at IS NULL AND s.expires_at>?2 AND u.disabled_at IS NULL AND u.email_verified_at IS NOT NULL",
        rusqlite::params![digest.as_slice(),unix_now()?], |r| r.get(0)).optional()
}

pub fn revoke_session(db: &Connection, token: &str) -> rusqlite::Result<()> {
    if token.len() != 64 { return Ok(()); }
    db.execute("UPDATE sessions SET revoked_at=?1 WHERE token_hash=?2 AND revoked_at IS NULL",
        rusqlite::params![unix_now()?,token_digest(token).as_slice()])?;
    Ok(())
}

#[cfg(test)]
mod session_tests {
    use super::*;
    #[test]
    fn verified_login_and_revocation() {
        let mut db = Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        let account = register(&mut db,"user@example.com","a long test password","Example").unwrap();
        assert!(login(&db,"user@example.com","a long test password").unwrap().is_none());
        db.execute("UPDATE users SET email_verified_at=1 WHERE id=?1",[&account.user_id]).unwrap();
        assert!(login(&db,"user@example.com","wrong").unwrap().is_none());
        let token = login(&db,"user@example.com","a long test password").unwrap().unwrap();
        assert_eq!(session_user(&db,&token).unwrap(),Some(account.user_id));
        revoke_session(&db,&token).unwrap();
        assert!(session_user(&db,&token).unwrap().is_none());
    }
}

pub fn issue_email_verification(db: &Connection, user_id: &str) -> rusqlite::Result<Option<String>> {
    let token = new_token().map_err(|_| rusqlite::Error::InvalidQuery)?;
    let digest = token_digest(&token);
    let count = db.execute(
        "INSERT INTO email_verifications(token_hash,user_id,expires_at) SELECT ?1,id,?2 FROM users WHERE id=?3 AND email_verified_at IS NULL AND disabled_at IS NULL ON CONFLICT(user_id) DO UPDATE SET token_hash=excluded.token_hash,expires_at=excluded.expires_at",
        rusqlite::params![digest.as_slice(),unix_now()?+3600,user_id])?;
    Ok((count == 1).then_some(token))
}

pub fn verify_email(db: &mut Connection, token: &str) -> rusqlite::Result<bool> {
    if token.len()!=64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) { return Ok(false); }
    let digest = token_digest(token);
    let now = unix_now()?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let count = tx.execute(
        "UPDATE users SET email_verified_at=?1 WHERE disabled_at IS NULL AND email_verified_at IS NULL AND id IN (SELECT user_id FROM email_verifications WHERE token_hash=?2 AND expires_at>?1)",
        rusqlite::params![now,digest.as_slice()])?;
    tx.execute("DELETE FROM email_verifications WHERE token_hash=?1",[digest.as_slice()])?;
    tx.commit()?;
    Ok(count==1)
}

#[cfg(test)]
mod verification_tests {
    use super::*;
    #[test]
    fn verification_is_single_use_and_rotates() {
        let mut db=Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        let account=register(&mut db,"verify@example.com","a long test password","Example").unwrap();
        let old=issue_email_verification(&db,&account.user_id).unwrap().unwrap();
        let new=issue_email_verification(&db,&account.user_id).unwrap().unwrap();
        assert!(!verify_email(&mut db,&old).unwrap());
        assert!(verify_email(&mut db,&new).unwrap());
        assert!(!verify_email(&mut db,&new).unwrap());
        assert!(issue_email_verification(&db,&account.user_id).unwrap().is_none());
    }
}

#[derive(serde::Serialize)]
pub struct VoiceSetting {
    pub voice_id: String,
    pub display_name: String,
    pub enabled: bool,
}

pub fn voice_settings(db: &Connection) -> rusqlite::Result<Vec<VoiceSetting>> {
    let mut stmt = db.prepare("SELECT voice_id,display_name,enabled FROM voice_settings ORDER BY voice_id")?;
    let rows = stmt.query_map([], |r| Ok(VoiceSetting { voice_id:r.get(0)?,display_name:r.get(1)?,enabled:r.get(2)? }))?;
    rows.collect()
}

pub fn update_voice_setting(db: &Connection, id: &str, name: &str, enabled: bool) -> rusqlite::Result<bool> {
    let name = name.trim();
    if name.is_empty() || name.chars().count()>100 || name.chars().any(char::is_control) { return Ok(false); }
    Ok(db.execute("UPDATE voice_settings SET display_name=?1,enabled=?2 WHERE voice_id=?3",
        rusqlite::params![name,enabled,id])? == 1)
}
