BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS email_verifications (
 token_hash BLOB PRIMARY KEY NOT NULL CHECK(length(token_hash)=32),
 user_id TEXT NOT NULL UNIQUE REFERENCES users(id) ON DELETE CASCADE,
 expires_at INTEGER NOT NULL
);
PRAGMA user_version = 2;
COMMIT;
