//! Lock-free atomic usage metering and Prometheus metrics exposition.

use serde::Serialize;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Default)]
struct MetricsInner {
    tts_requests_total: AtomicU64,
    tts_stream_requests_total: AtomicU64,
    tts_errors_total: AtomicU64,
    tts_characters_total: AtomicU64,
    tts_cache_hits_total: AtomicU64,
    tts_cache_misses_total: AtomicU64,
    tts_coalesced_total: AtomicU64,
    tts_latency_ms_sum: AtomicU64,
    tts_ttfa_ms_sum: AtomicU64,
    stt_requests_total: AtomicU64,
    stt_errors_total: AtomicU64,
    stt_audio_ms_total: AtomicU64,
    stt_latency_ms_sum: AtomicU64,
    ws_sessions_total: AtomicU64,
    ws_sessions_active: AtomicU64,
}

#[derive(Clone, Default)]
pub struct Metrics {
    inner: Arc<MetricsInner>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageSnapshot {
    pub tts_requests_total: u64,
    pub tts_stream_requests_total: u64,
    pub tts_errors_total: u64,
    pub tts_characters_total: u64,
    pub tts_cache_hits_total: u64,
    pub tts_cache_misses_total: u64,
    pub tts_coalesced_total: u64,
    pub tts_cache_hit_ratio: f64,
    pub tts_avg_latency_ms: f64,
    pub tts_avg_ttfa_ms: f64,
    pub stt_requests_total: u64,
    pub stt_errors_total: u64,
    pub stt_audio_ms_total: u64,
    pub stt_avg_latency_ms: f64,
    pub ws_sessions_total: u64,
    pub ws_sessions_active: u64,
    pub cache_entries: usize,
    pub cache_used_bytes: usize,
    pub cache_max_bytes: usize,
}

impl Metrics {
    pub fn record_tts_hit(&self, chars: usize, latency_ms: u64) {
        self.inner
            .tts_requests_total
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .tts_cache_hits_total
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .tts_characters_total
            .fetch_add(chars as u64, Ordering::Relaxed);
        self.inner
            .tts_latency_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
        self.inner
            .tts_ttfa_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
    }

    pub fn record_tts_coalesced(&self, chars: usize, latency_ms: u64) {
        self.inner
            .tts_requests_total
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .tts_coalesced_total
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .tts_characters_total
            .fetch_add(chars as u64, Ordering::Relaxed);
        self.inner
            .tts_latency_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
        self.inner
            .tts_ttfa_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
    }

    pub fn record_tts_miss(&self, chars: usize, latency_ms: u64, ttfa_ms: u64) {
        self.inner
            .tts_requests_total
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .tts_cache_misses_total
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .tts_characters_total
            .fetch_add(chars as u64, Ordering::Relaxed);
        self.inner
            .tts_latency_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
        self.inner
            .tts_ttfa_ms_sum
            .fetch_add(ttfa_ms, Ordering::Relaxed);
    }

    pub fn record_tts_stream_start(&self) {
        self.inner
            .tts_stream_requests_total
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_tts_error(&self) {
        self.inner.tts_errors_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_stt_ok(&self, audio_ms: u64, latency_ms: u64) {
        self.inner
            .stt_requests_total
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .stt_audio_ms_total
            .fetch_add(audio_ms, Ordering::Relaxed);
        self.inner
            .stt_latency_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
    }

    pub fn record_stt_error(&self) {
        self.inner.stt_errors_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn ws_opened(&self) {
        self.inner.ws_sessions_total.fetch_add(1, Ordering::Relaxed);
        self.inner
            .ws_sessions_active
            .fetch_add(1, Ordering::Relaxed);
    }

    pub fn ws_closed(&self) {
        self.inner
            .ws_sessions_active
            .fetch_sub(1, Ordering::Relaxed);
    }

    pub fn snapshot(
        &self,
        cache_entries: usize,
        cache_used_bytes: usize,
        cache_max_bytes: usize,
    ) -> UsageSnapshot {
        let tts_req = self.inner.tts_requests_total.load(Ordering::Relaxed);
        let hits = self.inner.tts_cache_hits_total.load(Ordering::Relaxed);
        let coalesced = self.inner.tts_coalesced_total.load(Ordering::Relaxed);
        let misses = self.inner.tts_cache_misses_total.load(Ordering::Relaxed);
        let stt_req = self.inner.stt_requests_total.load(Ordering::Relaxed);
        let denom = (hits + coalesced + misses).max(1);
        UsageSnapshot {
            tts_requests_total: tts_req,
            tts_stream_requests_total: self.inner.tts_stream_requests_total.load(Ordering::Relaxed),
            tts_errors_total: self.inner.tts_errors_total.load(Ordering::Relaxed),
            tts_characters_total: self.inner.tts_characters_total.load(Ordering::Relaxed),
            tts_cache_hits_total: hits,
            tts_cache_misses_total: misses,
            tts_coalesced_total: coalesced,
            tts_cache_hit_ratio: (hits + coalesced) as f64 / denom as f64,
            tts_avg_latency_ms: if tts_req > 0 {
                self.inner.tts_latency_ms_sum.load(Ordering::Relaxed) as f64 / tts_req as f64
            } else {
                0.0
            },
            tts_avg_ttfa_ms: if tts_req > 0 {
                self.inner.tts_ttfa_ms_sum.load(Ordering::Relaxed) as f64 / tts_req as f64
            } else {
                0.0
            },
            stt_requests_total: stt_req,
            stt_errors_total: self.inner.stt_errors_total.load(Ordering::Relaxed),
            stt_audio_ms_total: self.inner.stt_audio_ms_total.load(Ordering::Relaxed),
            stt_avg_latency_ms: if stt_req > 0 {
                self.inner.stt_latency_ms_sum.load(Ordering::Relaxed) as f64 / stt_req as f64
            } else {
                0.0
            },
            ws_sessions_total: self.inner.ws_sessions_total.load(Ordering::Relaxed),
            ws_sessions_active: self.inner.ws_sessions_active.load(Ordering::Relaxed),
            cache_entries,
            cache_used_bytes,
            cache_max_bytes,
        }
    }

    pub fn render_prometheus(
        &self,
        cache_entries: usize,
        cache_used_bytes: usize,
        cache_max_bytes: usize,
    ) -> String {
        let s = self.snapshot(cache_entries, cache_used_bytes, cache_max_bytes);
        format!(
            "# HELP swarai_tts_requests_total Total TTS synthesis requests.\n\
             # TYPE swarai_tts_requests_total counter\n\
             swarai_tts_requests_total {}\n\
             # HELP swarai_tts_stream_requests_total Total streaming TTS requests.\n\
             # TYPE swarai_tts_stream_requests_total counter\n\
             swarai_tts_stream_requests_total {}\n\
             # HELP swarai_tts_errors_total Total failed TTS requests.\n\
             # TYPE swarai_tts_errors_total counter\n\
             swarai_tts_errors_total {}\n\
             # HELP swarai_tts_characters_total Total characters synthesized.\n\
             # TYPE swarai_tts_characters_total counter\n\
             swarai_tts_characters_total {}\n\
             # HELP swarai_tts_cache_hits_total TTS cache hits.\n\
             # TYPE swarai_tts_cache_hits_total counter\n\
             swarai_tts_cache_hits_total {}\n\
             # HELP swarai_tts_cache_misses_total TTS cache misses.\n\
             # TYPE swarai_tts_cache_misses_total counter\n\
             swarai_tts_cache_misses_total {}\n\
             # HELP swarai_tts_coalesced_total Singleflight coalesced TTS requests.\n\
             # TYPE swarai_tts_coalesced_total counter\n\
             swarai_tts_coalesced_total {}\n\
             # HELP swarai_stt_requests_total Total STT transcription requests.\n\
             # TYPE swarai_stt_requests_total counter\n\
             swarai_stt_requests_total {}\n\
             # HELP swarai_stt_audio_ms_total Total audio milliseconds transcribed.\n\
             # TYPE swarai_stt_audio_ms_total counter\n\
             swarai_stt_audio_ms_total {}\n\
             # HELP swarai_ws_sessions_active Currently open WebSocket sessions.\n\
             # TYPE swarai_ws_sessions_active gauge\n\
             swarai_ws_sessions_active {}\n\
             # HELP swarai_tts_cache_entries Cached TTS audio entries.\n\
             # TYPE swarai_tts_cache_entries gauge\n\
             swarai_tts_cache_entries {}\n\
             # HELP swarai_tts_cache_bytes Bytes used by TTS cache.\n\
             # TYPE swarai_tts_cache_bytes gauge\n\
             swarai_tts_cache_bytes {}\n\
             # HELP swarai_tts_cache_max_bytes Configured TTS cache byte limit.\n\
             # TYPE swarai_tts_cache_max_bytes gauge\n\
             swarai_tts_cache_max_bytes {}\n",
            s.tts_requests_total,
            s.tts_stream_requests_total,
            s.tts_errors_total,
            s.tts_characters_total,
            s.tts_cache_hits_total,
            s.tts_cache_misses_total,
            s.tts_coalesced_total,
            s.stt_requests_total,
            s.stt_audio_ms_total,
            s.ws_sessions_active,
            s.cache_entries,
            s.cache_used_bytes,
            s.cache_max_bytes,
        )
    }
}
