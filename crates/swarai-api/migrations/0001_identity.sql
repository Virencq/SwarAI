PRAGMA foreign_keys = ON;
BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS users (
 id TEXT PRIMARY KEY NOT NULL,
 email_normalized TEXT NOT NULL UNIQUE,
 password_hash TEXT NOT NULL,
 email_verified_at INTEGER,
 disabled_at INTEGER,
 created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS organizations (
 id TEXT PRIMARY KEY NOT NULL,
 name TEXT NOT NULL,
 disabled_at INTEGER,
 created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS memberships (
 organization_id TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 role TEXT NOT NULL CHECK(role IN ('owner','admin','member')),
 PRIMARY KEY(organization_id,user_id)
);
CREATE TABLE IF NOT EXISTS platform_admins (
 user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
 granted_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
 token_hash BLOB PRIMARY KEY NOT NULL CHECK(length(token_hash)=32),
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 created_at INTEGER NOT NULL,
 expires_at INTEGER NOT NULL CHECK(expires_at > created_at),
 revoked_at INTEGER
);
CREATE INDEX IF NOT EXISTS sessions_user ON sessions(user_id);
CREATE TABLE IF NOT EXISTS api_keys (
 id TEXT PRIMARY KEY NOT NULL,
 organization_id TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
 created_by TEXT NOT NULL REFERENCES users(id),
 token_hash BLOB NOT NULL UNIQUE CHECK(length(token_hash)=32),
 label TEXT NOT NULL,
 created_at INTEGER NOT NULL,
 expires_at INTEGER CHECK(expires_at IS NULL OR expires_at > created_at),
 revoked_at INTEGER
);
CREATE INDEX IF NOT EXISTS api_keys_org ON api_keys(organization_id);
CREATE TABLE IF NOT EXISTS api_key_scopes (
 key_id TEXT NOT NULL REFERENCES api_keys(id) ON DELETE CASCADE,
 scope TEXT NOT NULL CHECK(scope IN ('speech:write','transcription:write','realtime:connect','usage:read')),
 PRIMARY KEY(key_id,scope)
);
PRAGMA user_version = 1;
COMMIT;
