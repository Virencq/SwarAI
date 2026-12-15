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
        0 => db.execute_batch(MIGRATION)?,
        1 => (),
        _ => return Err(rusqlite::Error::InvalidQuery),
    }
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
        assert_eq!(version, 1);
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
