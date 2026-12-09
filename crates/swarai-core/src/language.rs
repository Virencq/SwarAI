//! Lightweight transcript-language routing for Hindi, Indian English and Hinglish.
//!
//! This module operates on recognized text, not raw audio. It is a deterministic
//! post-STT fallback and must not be represented as acoustic language identification.

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TextLanguage {
    Hindi,
    English,
    Hinglish,
    Unknown,
}

impl TextLanguage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hindi => "hi-IN",
            Self::English => "en-IN",
            Self::Hinglish => "hi-en-IN",
            Self::Unknown => "und",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TextSegment {
    pub text: String,
    pub language: TextLanguage,
}

/// Detect language from Unicode script and a conservative Roman-Hindi lexicon.
/// Mixed Devanagari/Latin text is classified as Hinglish. Roman-Hindi detection
/// is deliberately conservative; ambiguous short phrases remain English/unknown.
pub fn detect_text_language(text: &str) -> TextLanguage {
    let mut devanagari = 0usize;
    let mut latin = 0usize;
    let mut letters = 0usize;

    for ch in text.chars() {
        if ch.is_alphabetic() {
            letters += 1;
            if ('\u{0900}'..='\u{097F}').contains(&ch) {
                devanagari += 1;
            } else if ch.is_ascii_alphabetic() {
                latin += 1;
            }
        }
    }

    if letters == 0 {
        return TextLanguage::Unknown;
    }
    if devanagari > 0 && latin > 0 {
        return TextLanguage::Hinglish;
    }
    if devanagari > 0 {
        return TextLanguage::Hindi;
    }
    if latin == 0 {
        return TextLanguage::Unknown;
    }

    const ROMAN_HINDI: &[&str] = &[
        "aap", "haan", "nahi", "nahin", "hai", "hain", "ho", "kaise",
        "kya", "kyun", "kyu", "mera", "meri", "aapka", "kripya",
        "dhanyavaad", "theek", "accha", "achha", "chahiye", "bataye",
        "bataiye", "karna", "kar", "raha", "rahi", "ji",
    ];
    let tokens: Vec<String> = text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let hindi_hits = tokens.iter().filter(|token| ROMAN_HINDI.contains(&token.as_str())).count();

    if hindi_hits >= 2 || (tokens.len() <= 3 && hindi_hits == 1) {
        TextLanguage::Hinglish
    } else {
        TextLanguage::English
    }
}

/// Split text into contiguous Devanagari and Latin/script-neutral spans.
/// Punctuation and whitespace stay attached to the preceding span. This is
/// useful for display and downstream voice selection; it is not word alignment.
pub fn segment_mixed_script(text: &str) -> Vec<TextSegment> {
    let mut result: Vec<TextSegment> = Vec::new();
    let mut current = String::new();
    let mut current_language: Option<TextLanguage> = None;

    for ch in text.chars() {
        let language = if ('\u{0900}'..='\u{097F}').contains(&ch) {
            Some(TextLanguage::Hindi)
        } else if ch.is_ascii_alphabetic() {
            Some(TextLanguage::English)
        } else {
            current_language
        };

        if let Some(next) = language {
            if let Some(existing) = current_language {
                if existing != next && !current.is_empty() {
                    result.push(TextSegment { text: std::mem::take(&mut current), language: existing });
                }
            }
            current_language = Some(next);
        }
        current.push(ch);
    }

    if !current.is_empty() {
        result.push(TextSegment {
            text: current,
            language: current_language.unwrap_or(TextLanguage::Unknown),
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_devanagari_hindi() {
        assert_eq!(detect_text_language("नमस्ते आप कैसे हैं"), TextLanguage::Hindi);
    }

    #[test]
    fn detects_mixed_hindi_english() {
        assert_eq!(detect_text_language("नमस्ते, how are you?"), TextLanguage::Hinglish);
    }

    #[test]
    fn detects_conservative_roman_hinglish() {
        assert_eq!(detect_text_language("aap kaise hain"), TextLanguage::Hinglish);
    }

    #[test]
    fn does_not_guess_from_ambiguous_short_text() {
        assert_eq!(detect_text_language("yes"), TextLanguage::English);
        assert_eq!(detect_text_language("12345"), TextLanguage::Unknown);
    }

    #[test]
    fn segments_mixed_script_without_losing_punctuation() {
        let parts = segment_mixed_script("नमस्ते, how are you?");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].text, "नमस्ते, ");
        assert_eq!(parts[1].text, "how are you?");
    }
}
