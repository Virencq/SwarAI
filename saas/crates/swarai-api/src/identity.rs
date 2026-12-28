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
        2 | 3 | 4 | 5 | 6 => (),
        _ => return Err(rusqlite::Error::InvalidQuery),
    }
    if version < 3 { db.execute_batch(include_str!("../migrations/0003_voice_settings.sql"))?; }
    if version < 4 { db.execute_batch("BEGIN IMMEDIATE; ALTER TABLE api_keys ADD COLUMN deleted_at INTEGER; PRAGMA user_version = 4; COMMIT;")?; }
    if version < 5 { db.execute_batch("BEGIN IMMEDIATE; CREATE TABLE organization_stt_vocabulary (organization_id TEXT PRIMARY KEY REFERENCES organizations(id) ON DELETE CASCADE, vocabulary TEXT NOT NULL CHECK(length(vocabulary)<=500)); PRAGMA user_version=5; COMMIT;")?; }
    if version < 6 { db.execute_batch(include_str!("../migrations/0006_kokoro_voices.sql"))?; }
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
        assert_eq!(version, 6);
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

// Privileged accounts are provisioned only through the local CLI, never signup.
pub fn create_platform_admin(db: &mut Connection, email: &str, password: &str) -> rusqlite::Result<()> {
    let email=email.trim().to_ascii_lowercase();
    if email.len()>254 || !email.is_ascii() || email.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control()) ||
        !email.split_once('@').is_some_and(|(local,domain)| !local.is_empty() && domain.contains('.') && !domain.contains('@')) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let hash=hash_password(password).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let id=new_token().map_err(|_| rusqlite::Error::InvalidQuery)?;
    let now=unix_now()?;
    let tx=db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute("INSERT INTO users(id,email_normalized,password_hash,email_verified_at,created_at) VALUES (?1,?2,?3,?4,?4)",rusqlite::params![id,email,hash,now])?;
    tx.execute("INSERT INTO platform_admins(user_id,granted_at) VALUES (?1,?2)",rusqlite::params![id,now])?;
    tx.commit()
}

pub fn platform_admin_session(db: &Connection, token: &str) -> rusqlite::Result<bool> {
    let Some(user)=session_user(db,token)? else { return Ok(false); };
    db.query_row("SELECT EXISTS(SELECT 1 FROM platform_admins WHERE user_id=?1)",[user],|r|r.get(0))
}

pub fn platform_admin_login(db: &Connection, email: &str, password: &str) -> rusqlite::Result<Option<String>> {
    if email.len()>254 || password.len()>1024 { return Ok(None); }
    let allowed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM users u JOIN platform_admins a ON a.user_id=u.id WHERE u.email_normalized=?1)",[email.trim().to_ascii_lowercase()],|r|r.get(0))?;
    if !allowed { return Ok(None); }
    login(db,email,password)
}

#[test]
fn platform_admin_credentials_are_separate_from_customers() {
    let mut db=Connection::open_in_memory().unwrap();
    initialize(&db).unwrap();
    let customer=register(&mut db,"customer@example.com","long customer password","Customer").unwrap();
    db.execute("UPDATE users SET email_verified_at=1 WHERE id=?1",[&customer.user_id]).unwrap();
    assert!(create_platform_admin(&mut db,"customer@example.com","long admin password").is_err());
    create_platform_admin(&mut db,"admin@example.com","long admin password").unwrap();
    assert!(create_platform_admin(&mut db,"admin@example.com","other admin password").is_err());
    assert!(platform_admin_login(&db,"customer@example.com","long customer password").unwrap().is_none());
    assert!(platform_admin_login(&db,"admin@example.com","wrong").unwrap().is_none());
    let customer_token=login(&db,"customer@example.com","long customer password").unwrap().unwrap();
    assert!(!platform_admin_session(&db,&customer_token).unwrap());
    let token=platform_admin_login(&db,"admin@example.com","long admin password").unwrap().unwrap();
    assert!(platform_admin_session(&db,&token).unwrap());
    revoke_session(&db,&token).unwrap();
    assert!(!platform_admin_session(&db,&token).unwrap());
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

const KEY_SCOPES: &[&str] = &["speech:write","transcription:write","realtime:connect","usage:read"];

#[derive(serde::Serialize)]
pub struct IssuedKey { pub id: String, pub token: String }

fn can_manage_keys(db: &Connection, user: &str, org: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM memberships m JOIN users u ON u.id=m.user_id JOIN organizations o ON o.id=m.organization_id WHERE m.user_id=?1 AND m.organization_id=?2 AND m.role IN ('owner','admin') AND u.disabled_at IS NULL AND u.email_verified_at IS NOT NULL AND o.disabled_at IS NULL)", rusqlite::params![user,org], |r| r.get(0))
}

// Studio uses an existing verified customer session, not a permanent API key.
pub fn authorize_studio_session(db: &Connection, session: &str, org: &str) -> rusqlite::Result<bool> {
    let Some(user)=session_user(db,session)? else { return Ok(false); };
    can_manage_keys(db,&user,org)
}

// Optional server-held recovery secret, independent of operator authentication.
// New keys are HMAC-derived from a random record ID; only their hash is stored.
pub fn recovery_secret() -> rusqlite::Result<Option<[u8;32]>> {
    let value=match std::env::var("SWARAI_KEY_RECOVERY_SECRET") {
        Ok(value)=>value,
        Err(std::env::VarError::NotPresent)=>return Ok(None),
        Err(_)=>return Err(rusqlite::Error::InvalidQuery),
    };
    if value.len()!=64 || !value.bytes().all(|b|b.is_ascii_hexdigit()) { return Err(rusqlite::Error::InvalidQuery); }
    let mut key=[0u8;32];
    for (i,byte) in key.iter_mut().enumerate() {
        *byte=u8::from_str_radix(&value[i*2..i*2+2],16).map_err(|_|rusqlite::Error::InvalidQuery)?;
    }
    Ok(Some(key))
}

fn derived_api_key(secret: &[u8;32], org: &str, id: &str) -> String {
    use hmac::{Hmac,Mac};
    let mut mac=Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts a 32-byte key");
    mac.update(b"swarai/api-key/v1\0");
    mac.update(org.as_bytes());
    mac.update(b"\0");
    mac.update(id.as_bytes());
    let bytes=mac.finalize().into_bytes();
    let hex:String=bytes.iter().map(|b|format!("{b:02x}")).collect();
    format!("swk_{hex}")
}

pub fn recoverable_api_key(secret: Option<&[u8;32]>, org: &str, id: &str, digest: &[u8]) -> Option<String> {
    let candidate=derived_api_key(secret?,org,id);
    // Legacy random tokens, and tokens from a different recovery secret,
    // cannot be reconstructed. Verify against the original stored hash.
    let expected=token_digest(&candidate);
    if digest.len()!=expected.len() { return None; }
    let difference=expected.iter().zip(digest).fold(0u8,|acc,(a,b)|acc|(*a^*b));
    (std::hint::black_box(difference)==0).then_some(candidate)
}

pub fn copy_api_key(db: &Connection, session: &str, org: &str, id: &str, secret: Option<&[u8;32]>) -> rusqlite::Result<Option<String>> {
    let Some(user)=session_user(db,session)? else { return Ok(None); };
    if !can_manage_keys(db,&user,org)? { return Ok(None); }
    let digest:Option<Vec<u8>>=db.query_row("SELECT token_hash FROM api_keys WHERE id=?1 AND organization_id=?2 AND revoked_at IS NULL AND deleted_at IS NULL AND (expires_at IS NULL OR expires_at>?3)",rusqlite::params![id,org,unix_now()?],|r|r.get(0)).optional()?;
    Ok(digest.and_then(|digest|recoverable_api_key(secret,org,id,&digest)))
}

pub fn issue_api_key(db: &mut Connection, session: &str, org: &str, label: &str, scopes: &[String], ttl_seconds: i64) -> rusqlite::Result<Option<IssuedKey>> {
    issue_api_key_with_recovery(db,session,org,label,scopes,ttl_seconds,recovery_secret()?.as_ref())
}

fn issue_api_key_with_recovery(db: &mut Connection, session: &str, org: &str, label: &str, scopes: &[String], ttl_seconds: i64, recovery: Option<&[u8;32]>) -> rusqlite::Result<Option<IssuedKey>> {
    let label=label.trim();
    if label.is_empty() || label.len()>100 || label.chars().any(char::is_control) || scopes.is_empty() || scopes.len()>4 || scopes.iter().any(|s| !KEY_SCOPES.contains(&s.as_str())) || !(60..=31536000).contains(&ttl_seconds) { return Ok(None); }
    let tx=db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let Some(user)=session_user(&tx,session)? else { return Ok(None); };
    if !can_manage_keys(&tx,&user,org)? { return Ok(None); }
    let id=new_token().map_err(|_| rusqlite::Error::InvalidQuery)?;
    let token=match recovery { Some(secret)=>derived_api_key(secret,org,&id), None=>format!("swk_{}",new_token().map_err(|_| rusqlite::Error::InvalidQuery)?) };
    let now=unix_now()?;
    tx.execute("INSERT INTO api_keys(id,organization_id,created_by,token_hash,label,created_at,expires_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",rusqlite::params![id,org,user,token_digest(&token).as_slice(),label,now,now+ttl_seconds])?;
    for scope in scopes { tx.execute("INSERT OR IGNORE INTO api_key_scopes(key_id,scope) VALUES (?1,?2)",rusqlite::params![id,scope])?; }
    tx.commit()?;
    Ok(Some(IssuedKey{id,token}))
}

pub fn authorize_api_key(db: &Connection, token: &str, scope: &str) -> rusqlite::Result<Option<String>> {
    if token.len()!=68 || !token.starts_with("swk_") || !token.as_bytes()[4..].iter().all(|b| b.is_ascii_hexdigit()) || !KEY_SCOPES.contains(&scope) { return Ok(None); }
    db.query_row("SELECT k.organization_id FROM api_keys k JOIN organizations o ON o.id=k.organization_id JOIN api_key_scopes s ON s.key_id=k.id WHERE k.token_hash=?1 AND s.scope=?2 AND k.revoked_at IS NULL AND k.deleted_at IS NULL AND (k.expires_at IS NULL OR k.expires_at>?3) AND o.disabled_at IS NULL",rusqlite::params![token_digest(token).as_slice(),scope,unix_now()?],|r|r.get(0)).optional()
}

pub fn revoke_api_key(db: &mut Connection, session: &str, org: &str, id: &str) -> rusqlite::Result<bool> {
    let tx=db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let Some(user)=session_user(&tx,session)? else { return Ok(false); };
    if !can_manage_keys(&tx,&user,org)? { return Ok(false); }
    let changed=tx.execute("UPDATE api_keys SET revoked_at=?1 WHERE id=?2 AND organization_id=?3 AND revoked_at IS NULL",rusqlite::params![unix_now()?,id,org])?;
    tx.commit()?;
    Ok(changed==1)
}

// Soft deletion preserves the credential record for operator oversight.
pub fn delete_api_key(db: &mut Connection, session: &str, org: &str, id: &str) -> rusqlite::Result<bool> {
    let tx=db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let Some(user)=session_user(&tx,session)? else { return Ok(false); };
    if !can_manage_keys(&tx,&user,org)? { return Ok(false); }
    let changed=tx.execute("UPDATE api_keys SET deleted_at=?1, revoked_at=COALESCE(revoked_at,?1) WHERE id=?2 AND organization_id=?3 AND deleted_at IS NULL",rusqlite::params![unix_now()?,id,org])?;
    tx.commit()?;
    Ok(changed==1)
}

#[cfg(test)]
mod api_key_tests {
    use super::*;
    #[test]
    fn scoped_keys_and_cross_tenant_revocation() {
        let mut db=Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        let a=register(&mut db,"a@example.com","a long test password","A").unwrap();
        let b=register(&mut db,"b@example.com","a long test password","B").unwrap();
        db.execute("UPDATE users SET email_verified_at=1",[]).unwrap();
        let sa=login(&db,"a@example.com","a long test password").unwrap().unwrap();
        let sb=login(&db,"b@example.com","a long test password").unwrap().unwrap();
        let scopes=vec!["speech:write".to_string()];
        assert!(issue_api_key(&mut db,&sb,&a.organization_id,"bad",&scopes,3600).unwrap().is_none());
        assert!(authorize_studio_session(&db,&sa,&a.organization_id).unwrap());
        assert!(!authorize_studio_session(&db,&sb,&a.organization_id).unwrap());
        assert!(!authorize_studio_session(&db,"invalid",&a.organization_id).unwrap());
        let key=issue_api_key(&mut db,&sa,&a.organization_id,"test",&scopes,3600).unwrap().unwrap();
        assert_eq!(authorize_api_key(&db,&key.token,"speech:write").unwrap(),Some(a.organization_id.clone()));
        assert!(authorize_api_key(&db,&key.token,"usage:read").unwrap().is_none());
        assert!(!revoke_api_key(&mut db,&sb,&b.organization_id,&key.id).unwrap());
        assert!(revoke_api_key(&mut db,&sa,&a.organization_id,&key.id).unwrap());
        assert!(authorize_api_key(&db,&key.token,"speech:write").unwrap().is_none());
        let replacement=issue_api_key(&mut db,&sa,&a.organization_id,"replacement",&scopes,3600).unwrap().unwrap();
        assert!(!delete_api_key(&mut db,&sb,&a.organization_id,&replacement.id).unwrap());
        assert!(!delete_api_key(&mut db,&sb,&b.organization_id,&replacement.id).unwrap());
        assert!(delete_api_key(&mut db,&sa,&a.organization_id,&replacement.id).unwrap());
        assert!(authorize_api_key(&db,&replacement.token,"speech:write").unwrap().is_none());
        assert!(!delete_api_key(&mut db,&sa,&a.organization_id,&replacement.id).unwrap());
        assert!(delete_api_key(&mut db,&sa,&a.organization_id,&key.id).unwrap());
        let remaining:i64=db.query_row("SELECT COUNT(*) FROM api_keys WHERE organization_id=?1 AND deleted_at IS NULL",[&a.organization_id],|r|r.get(0)).unwrap();
        assert_eq!(remaining,0);
    }
}


#[test]
fn recovered_key_matches_original_and_respects_tenant_and_revocation() {
    let mut db=Connection::open_in_memory().unwrap();
    initialize(&db).unwrap();
    let a=register(&mut db,"copy@example.com","long test password","A").unwrap();
    let b=register(&mut db,"other@example.com","long test password","B").unwrap();
    db.execute("UPDATE users SET email_verified_at=1",[]).unwrap();
    let sa=login(&db,"copy@example.com","long test password").unwrap().unwrap();
    let sb=login(&db,"other@example.com","long test password").unwrap().unwrap();
    let scopes=vec!["speech:write".to_owned()];
    let secret=[42u8;32];
    let key=issue_api_key_with_recovery(&mut db,&sa,&a.organization_id,"copy",&scopes,3600,Some(&secret)).unwrap().unwrap();
    let legacy=issue_api_key_with_recovery(&mut db,&sa,&a.organization_id,"legacy",&scopes,3600,None).unwrap().unwrap();
    assert_eq!(copy_api_key(&db,&sa,&a.organization_id,&key.id,Some(&secret)).unwrap(),Some(key.token.clone()));
    assert!(copy_api_key(&db,&sa,&a.organization_id,&legacy.id,Some(&secret)).unwrap().is_none());
    assert!(copy_api_key(&db,&sb,&a.organization_id,&key.id,Some(&secret)).unwrap().is_none());
    assert!(copy_api_key(&db,&sa,&a.organization_id,&key.id,Some(&[43u8;32])).unwrap().is_none());
    assert!(copy_api_key(&db,&sa,&a.organization_id,&key.id,None).unwrap().is_none());
    assert!(revoke_api_key(&mut db,&sa,&a.organization_id,&key.id).unwrap());
    assert!(copy_api_key(&db,&sa,&a.organization_id,&key.id,Some(&secret)).unwrap().is_none());
}


/// Vocabulary is always keyed by an authenticated organization, never a
/// caller-supplied organization ID on a speech endpoint.
pub fn stt_vocabulary(db: &Connection, org: &str) -> rusqlite::Result<String> {
    db.query_row("SELECT v.vocabulary FROM organization_stt_vocabulary v JOIN organizations o ON o.id=v.organization_id WHERE v.organization_id=?1 AND o.disabled_at IS NULL",[org],|r|r.get(0)).optional().map(|value|value.unwrap_or_default())
}

pub fn account_stt_vocabulary(db: &Connection, session: &str, org: &str) -> rusqlite::Result<Option<String>> {
    let Some(user)=session_user(db,session)? else { return Ok(None); };
    if !can_manage_keys(db,&user,org)? { return Ok(None); }
    stt_vocabulary(db,org).map(Some)
}

pub fn set_stt_vocabulary(db: &mut Connection, session: &str, org: &str, vocabulary: &str) -> rusqlite::Result<bool> {
    let tx=db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let Some(user)=session_user(&tx,session)? else { return Ok(false); };
    if !can_manage_keys(&tx,&user,org)? { return Ok(false); }
    if vocabulary.chars().count()>500 || vocabulary.chars().any(char::is_control) { return Ok(false); }
    if vocabulary.is_empty() {
        tx.execute("DELETE FROM organization_stt_vocabulary WHERE organization_id=?1",[org])?;
    } else {
        tx.execute("INSERT INTO organization_stt_vocabulary(organization_id,vocabulary) VALUES (?1,?2) ON CONFLICT(organization_id) DO UPDATE SET vocabulary=excluded.vocabulary",rusqlite::params![org,vocabulary])?;
    }
    tx.commit()?;
    Ok(true)
}

#[cfg(test)]
mod vocabulary_tests {
    use super::*;
    #[test]
    fn workspace_vocabulary_is_isolated_and_clearable() {
        let mut db=Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        let a=register(&mut db,"vocab-a@example.com","a long test password","A").unwrap();
        let b=register(&mut db,"vocab-b@example.com","a long test password","B").unwrap();
        db.execute("UPDATE users SET email_verified_at=1",[]).unwrap();
        let sa=login(&db,"vocab-a@example.com","a long test password").unwrap().unwrap();
        let sb=login(&db,"vocab-b@example.com","a long test password").unwrap().unwrap();
        assert!(set_stt_vocabulary(&mut db,&sa,&a.organization_id,"Neway, C-arm table").unwrap());
        assert!(!set_stt_vocabulary(&mut db,&sb,&a.organization_id,"other").unwrap());
        assert!(account_stt_vocabulary(&db,&sb,&a.organization_id).unwrap().is_none());
        assert_eq!(stt_vocabulary(&db,&b.organization_id).unwrap(),"");
        assert_eq!(stt_vocabulary(&db,&a.organization_id).unwrap(),"Neway, C-arm table");
        assert!(set_stt_vocabulary(&mut db,&sa,&a.organization_id,"").unwrap());
        assert_eq!(stt_vocabulary(&db,&a.organization_id).unwrap(),"");
    }
}
