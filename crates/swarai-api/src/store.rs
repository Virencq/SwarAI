//! Thread-safe voice profile & pronunciation dictionary store with optional
//! atomic JSON persistence under `SWARAI_DATA_DIR`.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::{SystemTime, UNIX_EPOCH},
};
use swarai_core::{
    ConsentRecord, PronunciationDictionary, PronunciationRule, VoiceCategory, VoiceProfile,
    VoiceSettings,
};

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedData {
    #[serde(default)]
    custom_voices: Vec<VoiceProfile>,
    #[serde(default)]
    settings_overrides: BTreeMap<String, VoiceSettings>,
    #[serde(default)]
    dictionaries: Vec<PronunciationDictionary>,
}

struct StoreInner {
    voices: BTreeMap<String, VoiceProfile>,
    dictionaries: BTreeMap<String, PronunciationDictionary>,
    data_file: Option<PathBuf>,
    sample_dir: Option<PathBuf>,
    next_id: u64,
}

#[derive(Clone)]
pub struct PlatformStore {
    inner: Arc<RwLock<StoreInner>>,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn builtin_voices() -> BTreeMap<String, VoiceProfile> {
    let mut map = BTreeMap::new();

    let mut charvi_labels = BTreeMap::new();
    charvi_labels.insert("accent".into(), "indian".into());
    charvi_labels.insert("gender".into(), "female".into());
    charvi_labels.insert("use_case".into(), "customer_support".into());
    map.insert(
        "charvi".into(),
        VoiceProfile {
            voice_id: "charvi".into(),
            name: "Charvi".into(),
            category: VoiceCategory::Premade,
            description: "Warm Hindi and Indian English female voice (Mithi Tiny built-in).".into(),
            base_voice: "charvi".into(),
            languages: vec!["hi".into(), "en".into(), "hi-en".into()],
            labels: charvi_labels,
            settings: VoiceSettings::default(),
            experimental: true,
            cloning_backend: "builtin".into(),
            consent: None,
        },
    );

    let mut satvik_labels = BTreeMap::new();
    satvik_labels.insert("accent".into(), "indian".into());
    satvik_labels.insert("gender".into(), "male".into());
    satvik_labels.insert("use_case".into(), "conversational".into());
    map.insert(
        "satvik".into(),
        VoiceProfile {
            voice_id: "satvik".into(),
            name: "Satvik".into(),
            category: VoiceCategory::Premade,
            description: "Balanced Hindi and Indian English male voice (Mithi Tiny built-in)."
                .into(),
            base_voice: "satvik".into(),
            languages: vec!["hi".into(), "en".into(), "hi-en".into()],
            labels: satvik_labels,
            settings: VoiceSettings::default(),
            experimental: true,
            cloning_backend: "builtin".into(),
            consent: None,
        },
    );

    let mut kavi_labels = BTreeMap::new();
    kavi_labels.insert("accent".into(), "indian".into());
    kavi_labels.insert("gender".into(), "male".into());
    kavi_labels.insert("tone".into(), "deep".into());
    kavi_labels.insert("use_case".into(), "narration".into());
    map.insert(
        "kavi_deep".into(),
        VoiceProfile {
            voice_id: "kavi_deep".into(),
            name: "Kavi Deep".into(),
            category: VoiceCategory::Generated,
            description:
                "Experimental deeper male profile derived from Satvik (-2 semitones playback pitch)."
                    .into(),
            base_voice: "kavi_deep".into(),
            languages: vec!["hi".into(), "en".into(), "hi-en".into()],
            labels: kavi_labels,
            settings: VoiceSettings {
                pitch_semitones: 0.0,
                speed: 1.0,
                ..VoiceSettings::default()
            },
            experimental: true,
            cloning_backend: "dsp_profile".into(),
            consent: None,
        },
    );

    map
}

fn default_dictionaries() -> BTreeMap<String, PronunciationDictionary> {
    let mut map = BTreeMap::new();
    let id = "india-defaults".to_owned();
    map.insert(
        id.clone(),
        PronunciationDictionary {
            id,
            name: "India Business Defaults".into(),
            description: "Common Indian business acronyms for clearer TTS pronunciation.".into(),
            version_id: "v1".into(),
            rules: vec![
                PronunciationRule {
                    string_to_replace: "GST".into(),
                    alias: Some("G S T".into()),
                    phoneme: None,
                    alphabet: None,
                    case_sensitive: true,
                },
                PronunciationRule {
                    string_to_replace: "OTP".into(),
                    alias: Some("O T P".into()),
                    phoneme: None,
                    alphabet: None,
                    case_sensitive: true,
                },
                PronunciationRule {
                    string_to_replace: "SwarAI".into(),
                    alias: Some("Swar A I".into()),
                    phoneme: None,
                    alphabet: None,
                    case_sensitive: false,
                },
            ],
            created_at_unix: unix_now(),
        },
    );
    map
}

fn make_slug_id(prefix: &str, name: &str, seq: u64) -> String {
    let slug: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let suffix = if slug.is_empty() { "item" } else { &slug };
    let mut hasher = Sha256::new();
    hasher.update(name.as_bytes());
    hasher.update(seq.to_le_bytes());
    hasher.update(unix_now().to_le_bytes());
    let hex = format!("{:x}", hasher.finalize());
    format!("{prefix}_{suffix}_{}", &hex[..8])
}

fn persist_atomic(path: &Path, inner: &StoreInner) -> std::io::Result<()> {
    let custom_voices: Vec<VoiceProfile> = inner
        .voices
        .values()
        .filter(|v| v.category == VoiceCategory::Cloned)
        .cloned()
        .collect();
    let mut settings_overrides = BTreeMap::new();
    for id in ["charvi", "satvik", "kavi_deep"] {
        if let Some(v) = inner.voices.get(id) {
            settings_overrides.insert(id.to_owned(), v.settings);
        }
    }
    let dictionaries: Vec<PronunciationDictionary> = inner.dictionaries.values().cloned().collect();
    let payload = PersistedData {
        custom_voices,
        settings_overrides,
        dictionaries,
    };
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

impl PlatformStore {
    pub fn from_env() -> Self {
        let data_file = std::env::var_os("SWARAI_DATA_DIR")
            .filter(|v| !v.is_empty())
            .map(|dir| PathBuf::from(dir).join("swarai_store.json"));
        Self::new(data_file)
    }

    pub fn new(data_file: Option<PathBuf>) -> Self {
        let mut voices = builtin_voices();
        let mut dictionaries = default_dictionaries();
        let sample_dir = data_file
            .as_ref()
            .and_then(|p| p.parent())
            .map(|parent| parent.join("voice_samples"));

        if let Some(ref path) = data_file {
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(saved) = serde_json::from_slice::<PersistedData>(&bytes) {
                    for (id, settings) in saved.settings_overrides {
                        if let Some(v) = voices.get_mut(&id) {
                            v.settings = settings.clamped();
                        }
                    }
                    for v in saved.custom_voices {
                        if !matches!(v.voice_id.as_str(), "charvi" | "satvik" | "kavi_deep") {
                            voices.insert(v.voice_id.clone(), v);
                        }
                    }
                    for d in saved.dictionaries {
                        dictionaries.insert(d.id.clone(), d);
                    }
                }
            }
        }

        Self {
            inner: Arc::new(RwLock::new(StoreInner {
                voices,
                dictionaries,
                data_file,
                sample_dir,
                next_id: 1,
            })),
        }
    }

    pub fn sample_path(&self, voice_id: &str) -> Option<PathBuf> {
        if !voice_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return None;
        }
        let guard = self.inner.read().ok()?;
        let path = guard.sample_dir.as_ref()?.join(format!("{voice_id}.wav"));
        path.is_file().then_some(path)
    }

    pub fn list_voices(&self, category: Option<&str>, search: Option<&str>) -> Vec<VoiceProfile> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        let search_lower = search.map(str::to_lowercase);
        let category_lower = category.map(|c| c.trim().to_ascii_lowercase());
        guard
            .voices
            .values()
            .filter(|v| {
                if let Some(ref cat) = category_lower {
                    let vcat = match v.category {
                        VoiceCategory::Premade => "premade",
                        VoiceCategory::Cloned => "cloned",
                        VoiceCategory::Generated => "generated",
                        VoiceCategory::Professional => "professional",
                    };
                    if vcat != cat {
                        return false;
                    }
                }
                if let Some(ref q) = search_lower {
                    if !q.is_empty() {
                        let hay_match = v.name.to_lowercase().contains(q)
                            || v.description.to_lowercase().contains(q)
                            || v.voice_id.to_lowercase().contains(q)
                            || v.labels.values().any(|lv| lv.to_lowercase().contains(q));
                        if !hay_match {
                            return false;
                        }
                    }
                }
                true
            })
            .cloned()
            .collect()
    }

    pub fn get_voice(&self, voice_id: &str) -> Option<VoiceProfile> {
        self.inner.read().ok()?.voices.get(voice_id).cloned()
    }

    pub fn voice_count(&self) -> usize {
        self.inner.read().map(|g| g.voices.len()).unwrap_or(0)
    }

    pub fn dictionary_count(&self) -> usize {
        self.inner.read().map(|g| g.dictionaries.len()).unwrap_or(0)
    }

    /// Register a consent-verified custom voice profile.
    /// Stores the validated WAV reference sample under `SWARAI_DATA_DIR/voice_samples/`
    /// when configured (0600 on Unix) so neural zero-shot cloning backends can use it.
    #[allow(clippy::too_many_arguments)]
    pub fn create_voice(
        &self,
        name: String,
        description: String,
        base_voice: String,
        labels: BTreeMap<String, String>,
        settings: VoiceSettings,
        speaker_name: String,
        consent_confirmed: bool,
        consent_reference: Option<String>,
        sample_bytes: Option<&[u8]>,
        neural_clone_available: bool,
    ) -> Result<VoiceProfile, &'static str> {
        if name.trim().is_empty() || name.chars().count() > 80 {
            return Err("Voice name must be between 1 and 80 characters.");
        }
        if !consent_confirmed || speaker_name.trim().is_empty() {
            return Err(
                "Explicit speaker consent confirmation and speaker_name are required for voice cloning.",
            );
        }
        if !matches!(base_voice.as_str(), "charvi" | "satvik" | "kavi_deep") {
            return Err("base_voice must be charvi, satvik, or kavi_deep.");
        }

        let source_sample_sha256 = sample_bytes.map(|b| format!("{:x}", Sha256::digest(b)));

        let mut guard = self
            .inner
            .write()
            .map_err(|_| "Voice store lock poisoned.")?;
        if guard.voices.len() >= 128 {
            return Err("Maximum custom voice profile limit (128) reached.");
        }
        guard.next_id += 1;
        let voice_id = make_slug_id("voice", &name, guard.next_id);

        let mut sample_persisted = false;
        if let (Some(bytes), Some(dir)) = (sample_bytes, guard.sample_dir.as_ref()) {
            if std::fs::create_dir_all(dir).is_ok() {
                let target = dir.join(format!("{voice_id}.wav"));
                let tmp = dir.join(format!("{voice_id}.wav.tmp"));
                if write_private_file(&tmp, bytes).is_ok() && std::fs::rename(&tmp, &target).is_ok()
                {
                    sample_persisted = true;
                } else {
                    let _ = std::fs::remove_file(&tmp);
                }
            }
        }

        let cloning_backend = if neural_clone_available && sample_persisted {
            "neural_zero_shot"
        } else {
            "dsp_profile"
        };

        let profile = VoiceProfile {
            voice_id: voice_id.clone(),
            name: name.trim().to_owned(),
            category: VoiceCategory::Cloned,
            description: description.trim().to_owned(),
            base_voice,
            languages: vec!["hi".into(), "en".into(), "hi-en".into()],
            labels,
            settings: settings.clamped(),
            experimental: true,
            cloning_backend: cloning_backend.into(),
            consent: Some(ConsentRecord {
                speaker_name: speaker_name.trim().to_owned(),
                consent_confirmed: true,
                consent_reference: consent_reference
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty()),
                source_sample_sha256,
                recorded_at_unix: unix_now(),
            }),
        };
        guard.voices.insert(voice_id, profile.clone());
        if let Some(ref path) = guard.data_file {
            let _ = persist_atomic(path, &guard);
        }
        Ok(profile)
    }

    pub fn delete_voice(&self, voice_id: &str) -> Result<bool, &'static str> {
        if matches!(voice_id, "charvi" | "satvik" | "kavi_deep") {
            return Err("Built-in voices cannot be deleted.");
        }
        let mut guard = self
            .inner
            .write()
            .map_err(|_| "Voice store lock poisoned.")?;
        let removed = guard.voices.remove(voice_id).is_some();
        if removed {
            // Revoke stored reference audio immediately on voice deletion.
            if let Some(ref dir) = guard.sample_dir {
                if voice_id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    let _ = std::fs::remove_file(dir.join(format!("{voice_id}.wav")));
                }
            }
            if let Some(ref path) = guard.data_file {
                let _ = persist_atomic(path, &guard);
            }
        }
        Ok(removed)
    }

    pub fn update_voice_settings(
        &self,
        voice_id: &str,
        settings: VoiceSettings,
    ) -> Option<VoiceSettings> {
        let mut guard = self.inner.write().ok()?;
        let clamped = settings.clamped();
        let profile = guard.voices.get_mut(voice_id)?;
        profile.settings = clamped;
        if let Some(ref path) = guard.data_file {
            let _ = persist_atomic(path, &guard);
        }
        Some(clamped)
    }

    pub fn list_dictionaries(&self) -> Vec<PronunciationDictionary> {
        self.inner
            .read()
            .map(|g| g.dictionaries.values().cloned().collect())
            .unwrap_or_default()
    }

    pub fn get_dictionary(&self, id: &str) -> Option<PronunciationDictionary> {
        self.inner.read().ok()?.dictionaries.get(id).cloned()
    }

    pub fn create_dictionary(
        &self,
        name: String,
        description: String,
        rules: Vec<PronunciationRule>,
    ) -> Result<PronunciationDictionary, &'static str> {
        if name.trim().is_empty() || name.chars().count() > 80 {
            return Err("Dictionary name must be between 1 and 80 characters.");
        }
        if rules.is_empty() || rules.len() > 256 {
            return Err("Dictionary must contain between 1 and 256 rules.");
        }
        if rules.iter().any(|r| {
            r.string_to_replace.trim().is_empty()
                || r.string_to_replace.chars().count() > 100
                || r.replacement().is_empty()
                || r.replacement().chars().count() > 200
        }) {
            return Err("Each rule must specify a non-empty string_to_replace and alias/phoneme.");
        }

        let mut guard = self
            .inner
            .write()
            .map_err(|_| "Dictionary store lock poisoned.")?;
        if guard.dictionaries.len() >= 64 {
            return Err("Maximum pronunciation dictionary limit (64) reached.");
        }
        guard.next_id += 1;
        let id = make_slug_id("dict", &name, guard.next_id);
        let version_hash = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&rules).unwrap_or_default())
        );
        let dict = PronunciationDictionary {
            id: id.clone(),
            name: name.trim().to_owned(),
            description: description.trim().to_owned(),
            version_id: version_hash[..10].to_owned(),
            rules,
            created_at_unix: unix_now(),
        };
        guard.dictionaries.insert(id, dict.clone());
        if let Some(ref path) = guard.data_file {
            let _ = persist_atomic(path, &guard);
        }
        Ok(dict)
    }

    pub fn delete_dictionary(&self, id: &str) -> bool {
        let Ok(mut guard) = self.inner.write() else {
            return false;
        };
        let removed = guard.dictionaries.remove(id).is_some();
        if removed {
            if let Some(ref path) = guard.data_file {
                let _ = persist_atomic(path, &guard);
            }
        }
        removed
    }
}

fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_consent_on_voice_creation_and_protects_builtins() {
        let store = PlatformStore::new(None);
        assert!(
            store
                .create_voice(
                    "Demo".into(),
                    "".into(),
                    "charvi".into(),
                    BTreeMap::new(),
                    VoiceSettings::default(),
                    "Alice".into(),
                    false,
                    None,
                    None,
                    false,
                )
                .is_err()
        );

        let created = store
            .create_voice(
                "Support Voice".into(),
                "Custom pitch profile".into(),
                "charvi".into(),
                BTreeMap::new(),
                VoiceSettings {
                    pitch_semitones: 1.5,
                    speed: 1.05,
                    ..VoiceSettings::default()
                },
                "Ananya".into(),
                true,
                Some("consent-2026-01".into()),
                Some(b"sample-bytes"),
                false,
            )
            .unwrap();
        assert_eq!(created.category, VoiceCategory::Cloned);
        assert_eq!(created.cloning_backend, "dsp_profile");
        assert!(created.consent.unwrap().source_sample_sha256.is_some());
        assert!(store.delete_voice("charvi").is_err());
        assert!(store.delete_voice(&created.voice_id).unwrap());
    }

    #[test]
    fn persists_consented_sample_and_deletes_on_revoke() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("swarai-store-{}-{nonce}", std::process::id()));
        let store = PlatformStore::new(Some(dir.join("swarai_store.json")));
        let created = store
            .create_voice(
                "Cloned Demo".into(),
                "Neural voice".into(),
                "charvi".into(),
                BTreeMap::new(),
                VoiceSettings::default(),
                "Priya".into(),
                true,
                Some("signed-01".into()),
                Some(b"RIFFfakewav"),
                true,
            )
            .unwrap();
        assert_eq!(created.cloning_backend, "neural_zero_shot");
        let sample = store
            .sample_path(&created.voice_id)
            .expect("sample persisted");
        assert!(sample.is_file());
        assert!(store.delete_voice(&created.voice_id).unwrap());
        assert!(!sample.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
