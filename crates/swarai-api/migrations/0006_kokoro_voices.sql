BEGIN IMMEDIATE;
INSERT OR IGNORE INTO voice_settings VALUES ('kokoro_beta','Kokoro Beta',1),('kokoro_psi','Kokoro Psi',1);
PRAGMA user_version=6;
COMMIT;
