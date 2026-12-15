BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS voice_settings (
 voice_id TEXT PRIMARY KEY NOT NULL,
 display_name TEXT NOT NULL CHECK(length(display_name) BETWEEN 1 AND 100),
 enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1))
);
INSERT OR IGNORE INTO voice_settings VALUES ('charvi','Charvi',1),('satvik','Satvik',1);
PRAGMA user_version=3;
COMMIT;
