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
