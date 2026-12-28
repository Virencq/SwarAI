//! Bounded byte-budget LRU + TTL synthesis cache with singleflight coalescing.
//!
//! Returns zero-copy `bytes::Bytes` on cache hits and coalesces duplicate
//! concurrent synthesis requests so the CPU worker pool only synthesizes a
//! given utterance once.

use axum::body::Bytes;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::watch;

pub type CacheKey = [u8; 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheStatus {
    Hit,
    Coalesced,
    Miss,
}

impl CacheStatus {
    pub fn as_header(self) -> &'static str {
        match self {
            Self::Hit => "HIT",
            Self::Coalesced => "COALESCED",
            Self::Miss => "MISS",
        }
    }
}

struct CacheEntry {
    audio: Bytes,
    detected_language: String,
    expires_at: Instant,
    generation: u64,
}

struct CacheInner {
    entries: HashMap<CacheKey, CacheEntry>,
    order: VecDeque<(CacheKey, u64)>,
    used_bytes: usize,
    next_generation: u64,
}

type InflightSender = watch::Sender<Option<Result<(Bytes, String), String>>>;
type InflightReceiver = watch::Receiver<Option<Result<(Bytes, String), String>>>;

pub enum FlightPermit {
    Cached {
        audio: Bytes,
        detected_language: String,
        status: CacheStatus,
    },
    Leader(FlightLeader),
}

pub struct FlightLeader {
    cache: AudioCache,
    key: CacheKey,
    sender: InflightSender,
    completed: bool,
}

impl FlightLeader {
    pub fn complete_ok(mut self, audio: Bytes, detected_language: String) {
        self.completed = true;
        self.cache
            .insert(self.key, audio.clone(), detected_language.clone());
        self.cache.remove_inflight(&self.key);
        let _ = self.sender.send(Some(Ok((audio, detected_language))));
    }

    pub fn complete_err(mut self, message: String) {
        self.completed = true;
        self.cache.remove_inflight(&self.key);
        let _ = self.sender.send(Some(Err(message)));
    }
}

impl Drop for FlightLeader {
    fn drop(&mut self) {
        if !self.completed {
            self.cache.remove_inflight(&self.key);
            let _ = self
                .sender
                .send(Some(Err("synthesis leader cancelled".into())));
        }
    }
}

#[derive(Clone)]
pub struct AudioCache {
    max_bytes: usize,
    ttl: Duration,
    inner: Arc<Mutex<CacheInner>>,
    inflight: Arc<Mutex<HashMap<CacheKey, InflightReceiver>>>,
}

impl AudioCache {
    pub fn new(max_bytes: usize, ttl: Duration) -> Self {
        Self {
            max_bytes,
            ttl,
            inner: Arc::new(Mutex::new(CacheInner {
                entries: HashMap::new(),
                order: VecDeque::new(),
                used_bytes: 0,
                next_generation: 1,
            })),
            inflight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Drop expired buffers without waiting for an identical request.
    pub fn purge_expired(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            let now = Instant::now();
            guard.entries.retain(|_, entry| entry.expires_at > now);
            guard.used_bytes = guard.entries.values().map(|entry| entry.audio.len()).sum();
            compact_stale_order(&mut guard);
        }
    }

    pub fn used_bytes(&self) -> usize {
        self.inner.lock().map(|g| g.used_bytes).unwrap_or(0)
    }

    pub fn entry_count(&self) -> usize {
        self.inner.lock().map(|g| g.entries.len()).unwrap_or(0)
    }

    pub fn key_for(
        text: &str,
        language: &str,
        voice: &str,
        output_format: &str,
        speed_bits: u32,
        pitch_bits: u32,
        dictionary_version: &str,
    ) -> CacheKey {
        let mut hasher = Sha256::new();
        hasher.update(b"swarai-tts-v1\0");
        hasher.update(language.as_bytes());
        hasher.update(b"\0");
        hasher.update(voice.as_bytes());
        hasher.update(b"\0");
        hasher.update(output_format.as_bytes());
        hasher.update(b"\0");
        hasher.update(speed_bits.to_le_bytes());
        hasher.update(pitch_bits.to_le_bytes());
        hasher.update(dictionary_version.as_bytes());
        hasher.update(b"\0");
        hasher.update(text.trim().as_bytes());
        hasher.finalize().into()
    }

    pub fn get(&self, key: &CacheKey) -> Option<(Bytes, String)> {
        if self.max_bytes == 0 {
            return None;
        }
        let now = Instant::now();
        let mut guard = self.inner.lock().ok()?;
        let (audio, lang) = {
            let entry = guard.entries.get(key)?;
            if entry.expires_at <= now {
                let removed = guard.entries.remove(key).unwrap();
                guard.used_bytes = guard.used_bytes.saturating_sub(removed.audio.len());
                return None;
            }
            (entry.audio.clone(), entry.detected_language.clone())
        };
        guard.next_generation = guard.next_generation.wrapping_add(1);
        let generation = guard.next_generation;
        if let Some(entry) = guard.entries.get_mut(key) {
            entry.generation = generation;
        }
        guard.order.push_back((*key, generation));
        compact_stale_order(&mut guard);
        Some((audio, lang))
    }

    pub fn insert(&self, key: CacheKey, audio: Bytes, detected_language: String) {
        if self.max_bytes == 0 || audio.is_empty() || audio.len() > self.max_bytes {
            return;
        }
        let now = Instant::now();
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };

        if let Some(prev) = guard.entries.remove(&key) {
            guard.used_bytes = guard.used_bytes.saturating_sub(prev.audio.len());
        }

        let new_bytes = audio.len();
        guard.next_generation = guard.next_generation.wrapping_add(1);
        let generation = guard.next_generation;

        guard.entries.insert(
            key,
            CacheEntry {
                audio,
                detected_language,
                expires_at: now + self.ttl,
                generation,
            },
        );
        guard.used_bytes = guard.used_bytes.saturating_add(new_bytes);
        guard.order.push_back((key, generation));

        // Evict expired first, then least-recently-used until within budget.
        while guard.used_bytes > self.max_bytes || guard.entries.len() > 1024 {
            let Some((candidate_key, candidate_gen)) = guard.order.pop_front() else {
                break;
            };
            let is_live = guard
                .entries
                .get(&candidate_key)
                .is_some_and(|e| e.generation == candidate_gen);
            if is_live {
                if let Some(removed) = guard.entries.remove(&candidate_key) {
                    guard.used_bytes = guard.used_bytes.saturating_sub(removed.audio.len());
                }
            }
        }
        compact_stale_order(&mut guard);
    }

    fn remove_inflight(&self, key: &CacheKey) {
        if let Ok(mut flights) = self.inflight.lock() {
            flights.remove(key);
        }
    }

    /// Coordinate cache lookup and singleflight deduplication for `key`.
    /// Duplicate concurrent misses await the leader's output instead of
    /// saturating the local CPU workers.
    pub async fn acquire_or_wait(&self, key: CacheKey) -> Result<FlightPermit, String> {
        if let Some((audio, detected_language)) = self.get(&key) {
            return Ok(FlightPermit::Cached {
                audio,
                detected_language,
                status: CacheStatus::Hit,
            });
        }

        let existing_rx = {
            let mut flights = self
                .inflight
                .lock()
                .map_err(|_| "inflight map poisoned".to_owned())?;
            // The leader may finish between the first lookup and acquiring
            // this lock. Recheck before electing a second leader.
            if let Some((audio, detected_language)) = self.get(&key) {
                return Ok(FlightPermit::Cached { audio, detected_language, status: CacheStatus::Hit });
            }
            if let Some(rx) = flights.get(&key) {
                Some(rx.clone())
            } else {
                let (tx, rx) = watch::channel(None);
                flights.insert(key, rx);
                return Ok(FlightPermit::Leader(FlightLeader {
                    cache: self.clone(),
                    key,
                    sender: tx,
                    completed: false,
                }));
            }
        };

        if let Some(mut rx) = existing_rx {
            loop {
                if let Some(result) = rx.borrow().clone() {
                    return match result {
                        Ok((audio, detected_language)) => Ok(FlightPermit::Cached {
                            audio,
                            detected_language,
                            status: CacheStatus::Coalesced,
                        }),
                        Err(err) => Err(err),
                    };
                }
                if rx.changed().await.is_err() {
                    return Err("synthesis leader stopped unexpectedly".into());
                }
            }
        }

        Err("failed to join synthesis flight".into())
    }
}

fn compact_stale_order(guard: &mut CacheInner) {
    if guard.order.len() > guard.entries.len().saturating_mul(4).saturating_add(64) {
        let mut fresh = VecDeque::with_capacity(guard.entries.len());
        while let Some((k, g)) = guard.order.pop_front() {
            if guard.entries.get(&k).is_some_and(|e| e.generation == g) {
                fresh.push_back((k, g));
            }
        }
        guard.order = fresh;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn caches_and_coalesces_duplicate_flights() {
        let cache = AudioCache::new(1024, Duration::from_secs(60));
        let key = AudioCache::key_for(
            "namaste",
            "hi",
            "charvi",
            "wav_24000",
            1.0f32.to_bits(),
            0.0f32.to_bits(),
            "",
        );

        let FlightPermit::Leader(leader) = cache.acquire_or_wait(key).await.unwrap() else {
            panic!("expected leader");
        };

        let cache_clone = cache.clone();
        let waiter = tokio::spawn(async move { cache_clone.acquire_or_wait(key).await.unwrap() });
        tokio::task::yield_now().await;

        leader.complete_ok(Bytes::from_static(b"WAVDATA"), "hi".into());
        let joined = waiter.await.unwrap();
        match joined {
            FlightPermit::Cached {
                audio,
                detected_language,
                status,
            } => {
                assert_eq!(&audio[..], b"WAVDATA");
                assert_eq!(detected_language, "hi");
                assert_eq!(status, CacheStatus::Coalesced);
            }
            FlightPermit::Leader(_) => panic!("expected coalesced follower"),
        }

        match cache.acquire_or_wait(key).await.unwrap() {
            FlightPermit::Cached { audio, status, .. } => {
                assert_eq!(&audio[..], b"WAVDATA");
                assert_eq!(status, CacheStatus::Hit);
            }
            FlightPermit::Leader(_) => panic!("expected cache hit"),
        }
    }

    #[test]
    fn expires_buffers_and_separates_scopes() {
        let cache = AudioCache::new(1024, Duration::ZERO);
        let a = AudioCache::key_for("tenant-a:hello", "en", "charvi", "wav", 0, 0, "");
        let b = AudioCache::key_for("tenant-b:hello", "en", "charvi", "wav", 0, 0, "");
        assert_ne!(a, b);
        cache.insert(a, Bytes::from_static(b"audio"), "en".into());
        assert!(cache.get(&b).is_none());
        cache.purge_expired();
        assert_eq!(cache.used_bytes(), 0);
        assert_eq!(cache.entry_count(), 0);
    }

    #[test]
    fn evicts_lru_when_budget_exceeded() {
        let cache = AudioCache::new(10, Duration::from_secs(60));
        let k1 = AudioCache::key_for("one", "en", "charvi", "pcm_24000", 0, 0, "");
        let k2 = AudioCache::key_for("two", "en", "charvi", "pcm_24000", 0, 0, "");
        let k3 = AudioCache::key_for("three", "en", "charvi", "pcm_24000", 0, 0, "");
        cache.insert(k1, Bytes::from_static(b"12345"), "en".into());
        cache.insert(k2, Bytes::from_static(b"67890"), "en".into());
        // Touch k1 so k2 becomes least-recently-used.
        assert!(cache.get(&k1).is_some());
        cache.insert(k3, Bytes::from_static(b"abcde"), "en".into());
        assert!(cache.get(&k1).is_some());
        assert!(cache.get(&k2).is_none());
        assert!(cache.get(&k3).is_some());
        assert_eq!(cache.used_bytes(), 10);
    }
}
