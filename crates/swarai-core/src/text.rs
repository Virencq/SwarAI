//! Fast pure-Rust language detection, Hinglish routing, sentence chunking,
//! and pronunciation dictionary preprocessing. Zero regex overhead.

use crate::{LanguageDetection, LanguageDetector, LanguageMode, PronunciationRule};

/// Curated high-frequency Romanized Hindi/Hinglish tokens for zero-model routing.
const HINGLISH_MARKERS: &[&str] = &[
    "aap",
    "aapka",
    "aapki",
    "aapko",
    "accha",
    "achha",
    "agar",
    "apna",
    "apne",
    "apni",
    "aur",
    "bahut",
    "baje",
    "batayein",
    "bataiye",
    "bilkul",
    "bol",
    "chahiye",
    "dhanyawad",
    "hai",
    "hain",
    "hamara",
    "hamare",
    "hoga",
    "hogi",
    "hoon",
    "hua",
    "hui",
    "hum",
    "iska",
    "iske",
    "ja",
    "jayegi",
    "jayega",
    "ji",
    "kab",
    "kaise",
    "kal",
    "kar",
    "karna",
    "karo",
    "ke",
    "ki",
    "kitna",
    "kitne",
    "ko",
    "kya",
    "kyu",
    "kyun",
    "kripya",
    "kuch",
    "lakh",
    "lekin",
    "liye",
    "main",
    "mein",
    "mera",
    "mere",
    "meri",
    "mil",
    "nahi",
    "namaste",
    "namaskar",
    "paas",
    "pahunch",
    "par",
    "pehle",
    "raha",
    "rahe",
    "rahi",
    "raho",
    "rupaye",
    "sab",
    "sakta",
    "sakti",
    "sakte",
    "se",
    "shukriya",
    "subah",
    "tak",
    "theek",
    "thik",
    "toh",
    "tum",
    "woh",
    "ya",
    "yeh",
    "zaroor",
    "zyada",
];

#[inline]
pub fn is_devanagari(ch: char) -> bool {
    matches!(ch, '\u{0900}'..='\u{097F}' | '\u{A8E0}'..='\u{A8FF}')
}

/// Fast rule-based detector for Hindi, Indian English, and Hinglish text.
#[derive(Debug, Default, Clone, Copy)]
pub struct RuleBasedLanguageDetector;

impl RuleBasedLanguageDetector {
    pub fn detect_static(text: &str) -> LanguageDetection {
        let mut devanagari_chars = 0usize;
        let mut latin_chars = 0usize;
        for ch in text.chars() {
            if is_devanagari(ch) && !matches!(ch, '।' | '॥') {
                devanagari_chars += 1;
            } else if ch.is_ascii_alphabetic() {
                latin_chars += 1;
            }
        }

        let total_letters = devanagari_chars + latin_chars;
        if total_letters == 0 {
            return LanguageDetection {
                language: "en".into(),
                mode: LanguageMode::Auto,
                confidence: 0.25,
                devanagari_ratio: 0.0,
            };
        }

        let dev_ratio = devanagari_chars as f32 / total_letters as f32;
        if dev_ratio >= 0.80 {
            return LanguageDetection {
                language: "hi".into(),
                mode: LanguageMode::HindiIn,
                confidence: (0.75 + 0.25 * dev_ratio).min(0.99),
                devanagari_ratio: dev_ratio,
            };
        }
        if dev_ratio >= 0.15 {
            return LanguageDetection {
                language: "hi-en".into(),
                mode: LanguageMode::HinglishIn,
                confidence: 0.85,
                devanagari_ratio: dev_ratio,
            };
        }

        // Check Romanized Hinglish lexical ratio.
        let mut word_count = 0usize;
        let mut marker_hits = 0usize;
        for token in text.split(|c: char| !c.is_ascii_alphabetic()) {
            if token.is_empty() {
                continue;
            }
            word_count += 1;
            if token.len() <= 12 {
                let lower = token.to_ascii_lowercase();
                if HINGLISH_MARKERS.contains(&lower.as_str()) {
                    marker_hits += 1;
                }
            }
        }

        if word_count > 0 {
            let hit_ratio = marker_hits as f32 / word_count as f32;
            if marker_hits >= 2 || (word_count <= 4 && marker_hits >= 1 && hit_ratio >= 0.25) {
                if hit_ratio >= 0.65 {
                    return LanguageDetection {
                        language: "hi".into(),
                        mode: LanguageMode::HindiIn,
                        confidence: (0.65 + 0.25 * hit_ratio).min(0.92),
                        devanagari_ratio: dev_ratio,
                    };
                }
                return LanguageDetection {
                    language: "hi-en".into(),
                    mode: LanguageMode::HinglishIn,
                    confidence: (0.60 + 0.30 * hit_ratio).min(0.92),
                    devanagari_ratio: dev_ratio,
                };
            }
        }

        LanguageDetection {
            language: "en".into(),
            mode: LanguageMode::EnglishIn,
            confidence: (0.75 + 0.20 * (1.0 - dev_ratio)).min(0.97),
            devanagari_ratio: dev_ratio,
        }
    }
}

impl LanguageDetector for RuleBasedLanguageDetector {
    fn detect(&self, text: &str) -> LanguageDetection {
        Self::detect_static(text)
    }
}

/// Resolve a user-requested TTS language parameter (`hi`, `en`, `auto`, `hinglish`,
/// `hi-in`, `en-in`, `hi-en`) into a detected mode and dominant TTS engine language (`"hi"` or `"en"`).
pub fn resolve_tts_language(requested: &str, text: &str) -> Result<(&'static str, String), ()> {
    let norm = requested.trim().to_ascii_lowercase();
    match norm.as_str() {
        "hi" | "hi-in" | "hindi" | "hindi_in" => Ok(("hi", "hi".into())),
        "en" | "en-in" | "en-us" | "english" | "english_in" => Ok(("en", "en".into())),
        "auto" | "" => {
            let det = RuleBasedLanguageDetector::detect_static(text);
            let engine_lang = if det.language == "hi" || det.devanagari_ratio >= 0.45 {
                "hi"
            } else {
                "en"
            };
            Ok((engine_lang, det.language))
        }
        "hinglish" | "hi-en" | "hi-en-in" | "hinglish_in" => {
            let det = RuleBasedLanguageDetector::detect_static(text);
            let engine_lang = if det.devanagari_ratio >= 0.45 {
                "hi"
            } else {
                "en"
            };
            Ok((engine_lang, "hi-en".into()))
        }
        _ => Err(()),
    }
}

/// A contiguous text span paired with the recommended TTS language (`"hi"` or `"en"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageSpan {
    pub language: &'static str,
    pub text: String,
}

/// Split a Hinglish/mixed-script sentence into script-coherent spans so a bilingual
/// backend without native code-switching can synthesize Devanagari with `lang="hi"`
/// and Latin with `lang="en"`.
pub fn split_code_switched_spans(text: &str, default_lang: &'static str) -> Vec<LanguageSpan> {
    let mut spans: Vec<LanguageSpan> = Vec::new();
    let mut current_lang: Option<&'static str> = None;
    let mut current_buf = String::new();

    for word in text.split_whitespace() {
        let mut dev = 0usize;
        let mut lat = 0usize;
        for ch in word.chars() {
            if is_devanagari(ch) && !matches!(ch, '।' | '॥') {
                dev += 1;
            } else if ch.is_ascii_alphabetic() {
                lat += 1;
            }
        }
        let word_lang = if dev > 0 && lat == 0 {
            "hi"
        } else if lat > 0 && dev == 0 {
            "en"
        } else if dev > lat {
            "hi"
        } else {
            current_lang.unwrap_or(default_lang)
        };

        if current_lang == Some(word_lang) {
            if !current_buf.is_empty() {
                current_buf.push(' ');
            }
            current_buf.push_str(word);
        } else {
            if let Some(prev) = current_lang {
                if !current_buf.is_empty() {
                    spans.push(LanguageSpan {
                        language: prev,
                        text: std::mem::take(&mut current_buf),
                    });
                }
            }
            current_lang = Some(word_lang);
            current_buf.push_str(word);
        }
    }

    if let Some(last_lang) = current_lang {
        if !current_buf.is_empty() {
            spans.push(LanguageSpan {
                language: last_lang,
                text: current_buf,
            });
        }
    }

    if spans.is_empty() && !text.trim().is_empty() {
        spans.push(LanguageSpan {
            language: default_lang,
            text: text.trim().to_owned(),
        });
    }
    spans
}

const ABBREVIATIONS: &[&str] = &[
    "dr.", "mr.", "mrs.", "ms.", "rs.", "st.", "e.g.", "i.e.", "vs.",
];

fn ends_with_abbreviation(buffer: &str) -> bool {
    let lower = buffer.trim_end().to_ascii_lowercase();
    ABBREVIATIONS.iter().any(|abbr| lower.ends_with(abbr))
}

/// Split long text into natural sentence/clause chunks bounded by `max_chars`
/// so streaming TTS can emit first audio immediately without hurting prosody.
pub fn split_into_sentences(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(24);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut chars = trimmed.chars().peekable();

    while let Some(ch) = chars.next() {
        current.push(ch);

        let is_newline = ch == '\n';
        let is_sentence_punct = matches!(ch, '।' | '॥' | '?' | '!' | ';');
        let is_period = ch == '.';

        let should_flush = if is_newline || is_sentence_punct {
            true
        } else if is_period {
            let next = chars.peek().copied();
            let followed_by_space_or_end = next.is_none_or(|c| c.is_whitespace());
            followed_by_space_or_end && !ends_with_abbreviation(&current)
        } else {
            false
        };

        if should_flush {
            let piece = current.trim();
            if !piece.is_empty() {
                push_bounded_chunk(&mut chunks, piece, max_chars);
            }
            current.clear();
        }
    }

    let leftover = current.trim();
    if !leftover.is_empty() {
        push_bounded_chunk(&mut chunks, leftover, max_chars);
    }

    chunks
}

fn push_bounded_chunk(out: &mut Vec<String>, piece: &str, max_chars: usize) {
    if piece.chars().count() <= max_chars {
        out.push(piece.to_owned());
        return;
    }

    let mut current = String::new();
    for word in piece.split_whitespace() {
        let word_len = word.chars().count();
        let cur_len = current.chars().count();
        if !current.is_empty() && cur_len + 1 + word_len > max_chars {
            out.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        out.push(current);
    }
}

/// Apply pronunciation dictionary rules using longest-match-first replacement.
/// ASCII word aliases respect word boundaries so `"ai"` does not rewrite `"paid"`.
pub fn apply_pronunciation_dictionary(text: &str, rules: &[PronunciationRule]) -> String {
    if rules.is_empty() || text.is_empty() {
        return text.to_owned();
    }
    let mut sorted: Vec<&PronunciationRule> = rules
        .iter()
        .filter(|r| !r.string_to_replace.is_empty())
        .collect();
    sorted.sort_by(|a, b| b.string_to_replace.len().cmp(&a.string_to_replace.len()));

    let mut result = text.to_owned();
    for rule in sorted {
        let target = rule.string_to_replace.as_str();
        let replacement = rule.replacement();
        if replacement.is_empty() {
            continue;
        }
        let target_is_ascii_word = target
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-');
        let target_lower = target.to_lowercase();
        let target_len = target.chars().count();
        let mut out = String::with_capacity(result.len());
        let indices: Vec<(usize, char)> = result.char_indices().collect();
        let mut i = 0usize;
        let mut changed = false;

        while i < indices.len() {
            if i + target_len <= indices.len() {
                let start_byte = indices[i].0;
                let end_byte = indices
                    .get(i + target_len)
                    .map(|(b, _)| *b)
                    .unwrap_or(result.len());
                let slice = &result[start_byte..end_byte];
                let matches = if rule.case_sensitive {
                    slice == target
                } else {
                    slice.to_lowercase() == target_lower
                };
                if matches {
                    let prev_ok = if target_is_ascii_word {
                        i == 0 || !indices[i - 1].1.is_alphanumeric()
                    } else {
                        true
                    };
                    let next_ok = if target_is_ascii_word {
                        i + target_len == indices.len()
                            || !indices[i + target_len].1.is_alphanumeric()
                    } else {
                        true
                    };
                    if prev_ok && next_ok {
                        out.push_str(replacement);
                        i += target_len;
                        changed = true;
                        continue;
                    }
                }
            }
            out.push(indices[i].1);
            i += 1;
        }
        if changed {
            result = out;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_hindi_english_and_hinglish() {
        let hi = RuleBasedLanguageDetector::detect_static("नमस्ते, आप कैसे हैं?");
        assert_eq!(hi.language, "hi");
        assert_eq!(hi.mode, LanguageMode::HindiIn);

        let en = RuleBasedLanguageDetector::detect_static("Your order is ready for delivery.");
        assert_eq!(en.language, "en");
        assert_eq!(en.mode, LanguageMode::EnglishIn);

        let mix = RuleBasedLanguageDetector::detect_static(
            "Your order is ready. Kya main delivery schedule confirm kar sakti hoon?",
        );
        assert_eq!(mix.language, "hi-en");
        assert_eq!(mix.mode, LanguageMode::HinglishIn);

        let script_mix =
            RuleBasedLanguageDetector::detect_static("कल morning delivery team आ जाएगी");
        assert_eq!(script_mix.language, "hi-en");
    }

    #[test]
    fn splits_sentences_including_devanagari_danda_and_respects_abbreviations() {
        let text = "Dr. Sharma is here. नमस्ते, आप कैसे हैं? Your total is Rs. 1,40,000। Call us!";
        let chunks = split_into_sentences(text, 120);
        assert_eq!(chunks.len(), 4);
        assert!(chunks[0].starts_with("Dr. Sharma"));
        assert!(chunks[1].starts_with("नमस्ते"));
        assert!(chunks[2].contains("Rs. 1,40,000।"));
        assert_eq!(chunks[3], "Call us!");
    }

    #[test]
    fn splits_mixed_script_spans_cleanly() {
        let spans = split_code_switched_spans("नमस्ते, your order is तैयार है", "en");
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0].language, "hi");
        assert_eq!(spans[1].language, "en");
        assert_eq!(spans[2].language, "hi");
    }

    #[test]
    fn applies_pronunciation_dictionary_with_word_boundaries() {
        let rules = vec![
            PronunciationRule {
                string_to_replace: "AI".into(),
                alias: Some("A I".into()),
                phoneme: None,
                alphabet: None,
                case_sensitive: false,
            },
            PronunciationRule {
                string_to_replace: "SwarAI".into(),
                alias: Some("Swar A I".into()),
                phoneme: None,
                alphabet: None,
                case_sensitive: false,
            },
        ];
        assert_eq!(
            apply_pronunciation_dictionary("SwarAI paid for AI voice", &rules),
            "Swar A I paid for A I voice"
        );
    }
}
