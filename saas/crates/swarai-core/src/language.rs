//! Lightweight Unicode/script routing. No extra model, network or language
//! classifier. Shared-script languages and romanized text are inherently ambiguous.
use serde::Serialize;

pub const EDGE_LANGUAGES: &[&str] = &["en","hi","bn","gu","kn","ml","mr","or","pa","ta","te"];
pub const PLANNED_LANGUAGES: &[&str] = &["as","brx","doi","ks","kok","mai","mni","ne","sa","sat","sd","ur"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Segment {
    pub language: &'static str,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub language: &'static str,
    pub segments: Vec<Segment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanguageError {
    Unsupported,
    Mismatch,
    NativeScriptRequired,
    Empty,
}

pub fn normalize(value: &str) -> Option<&'static str> {
    let value = value.trim().to_ascii_lowercase().replace('_', "-");
    match value.as_str() {
        "auto" => Some("auto"),
        "en"|"en-in"|"en-us"|"en-gb"|"english"|"english-in" => Some("en"),
        "hi"|"hi-in"|"hindi"|"hindi-in" => Some("hi"),
        "hinglish"|"hinglish-in"|"hi-en"|"hi-latn" => Some("hi-en"),
        "bn"|"bn-in"|"bengali" => Some("bn"),
        "gu"|"gu-in"|"gujarati" => Some("gu"),
        "kn"|"kn-in"|"kannada" => Some("kn"),
        "ml"|"ml-in"|"malayalam" => Some("ml"),
        "mr"|"mr-in"|"marathi" => Some("mr"),
        "or"|"or-in"|"od"|"odia"|"oriya" => Some("or"),
        "pa"|"pa-in"|"pa-guru"|"punjabi" => Some("pa"),
        "ta"|"ta-in"|"tamil" => Some("ta"),
        "te"|"te-in"|"telugu" => Some("te"),
        "as"|"as-in"|"assamese" => Some("as"),
        "brx"|"doi"|"ks"|"kok"|"mai"|"mni"|"ne"|"sa"|"sat"|"sd"|"ur" => PLANNED_LANGUAGES.iter().copied().find(|&l| l == value.as_str()),
        _ => None,
    }
}

// Assign signs and punctuation to adjacent spoken spans. Shared Bengali /
// Assamese and Devanagari scripts require an explicit language for certainty.
fn script(c: char) -> Option<&'static str> {
    if c.is_numeric() || c.is_whitespace() || matches!(c, '।'|'॥'| '\u{200c}'|'\u{200d}') { return None; }
    match c as u32 {
        0x0041..=0x005A | 0x0061..=0x007A | 0x00C0..=0x024F | 0x1E00..=0x1EFF if c.is_alphabetic() => Some("en"),
        0x0900..=0x097F | 0xA8E0..=0xA8FF => Some("hi"),
        0x0980..=0x09FF => Some("bn"),
        0x0A00..=0x0A7F => Some("pa"),
        0x0A80..=0x0AFF => Some("gu"),
        0x0B00..=0x0B7F => Some("or"),
        0x0B80..=0x0BFF => Some("ta"),
        0x0C00..=0x0C7F => Some("te"),
        0x0C80..=0x0CFF => Some("kn"),
        0x0D00..=0x0D7F => Some("ml"),
        _ if c.is_alphabetic() => Some("unsupported"),
        _ => None,
    }
}

fn devanagari_language(text: &str, explicit: Option<&str>) -> &'static str {
    if explicit == Some("mr") { return "mr"; }
    if matches!(explicit, Some("hi"|"hi-en")) { return "hi"; }
    // Common Marathi function words, not a general language classifier.
    if text.split(|c: char| c.is_whitespace() || matches!(c, ','|'.'|'?'|'!'|'।')).any(|word|
        matches!(word, "आहे"|"आहेत"|"तुम्हाला"|"आम्ही"|"आमच्या"|"मला"|"करूया"|"तुमचे"|"नाही"|"कृपया")) &&
        text.split_whitespace().any(|word| matches!(word.trim_matches(|c: char| matches!(c, ','|'.'|'?'|'!'|'।')), "आहे"|"आहेत"|"तुम्हाला"|"आम्ही"|"आमच्या"|"नाही"|"करूया")) {
        "mr"
    } else { "hi" }
}

fn bengali_language(text: &str, explicit: Option<&str>) -> &'static str {
    if explicit == Some("as") || (text.contains('ৰ') || text.contains('ৱ')) { "as" } else { "bn" }
}

fn looks_roman_hindi(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let count = lower.split(|c: char| !c.is_ascii_alphabetic()).filter(|w|
        matches!(*w, "namaste"|"namaskar"|"aap"|"aapko"|"mujhe"|"chahiye"|"hain"|"hai"|
            "kya"|"kaise"|"kripya"|"dhanyavaad"|"theek"|"haan"|"nahi"|"bataiye"|"kijiye"|"karna")).count();
    count >= 2 || lower.split(|c: char| !c.is_ascii_alphabetic()).any(|w| matches!(w, "chahiye"|"dhanyavaad"|"bataiye"))
}

pub fn plan(text: &str, language: Option<&str>) -> Result<Plan, LanguageError> {
    let explicit = match language {
        None => None,
        Some(value) => Some(normalize(value).ok_or(LanguageError::Unsupported)?).filter(|&l| l != "auto"),
    };
    if explicit.is_some_and(|l| PLANNED_LANGUAGES.contains(&l)) { return Err(LanguageError::Unsupported); }
    if text.trim().is_empty() { return Err(LanguageError::Empty); }
    let devanagari = devanagari_language(text, explicit);
    let bengali = bengali_language(text, explicit);
    let mut segments: Vec<Segment> = Vec::new();
    let mut pending = String::new();
    for c in text.chars() {
        let lang = match script(c) {
            Some("hi") => Some(devanagari),
            Some("bn") => Some(bengali),
            Some("unsupported"|"as") => return Err(LanguageError::Unsupported),
            other => other,
        };
        if let Some(lang) = lang {
            if lang == "as" { return Err(LanguageError::Unsupported); }
            if let Some(wanted) = explicit {
                if lang != "en" && lang != wanted && !(wanted == "hi-en" && lang == "hi") {
                    return Err(LanguageError::Mismatch);
                }
            }
            match segments.last_mut() {
                Some(last) if last.language == lang => {
                    last.text.push_str(&pending);
                    last.text.push(c);
                }
                _ => {
                    if let Some(last) = segments.last_mut() {
                        last.text.push_str(&pending);
                        pending.clear();
                    }
                    let mut part = std::mem::take(&mut pending);
                    part.push(c);
                    segments.push(Segment { language: lang, text: part });
                }
            }
            pending.clear();
        } else { pending.push(c); }
    }
    if let Some(last) = segments.last_mut() { last.text.push_str(&pending); }
    else { segments.push(Segment { language: explicit.filter(|&l| l != "hi-en").unwrap_or("en"), text: pending }); }

    let latin_only = segments.iter().all(|s| s.language == "en");
    // Roman-only regional text cannot reliably be distinguished from English.
    // Ask AgentOS to generate native script instead of pronouncing it in English.
    if latin_only && text.chars().any(|c| c.is_alphabetic()) &&
        (explicit.is_some_and(|l| l != "en") || (explicit.is_none() && looks_roman_hindi(text))) {
        return Err(LanguageError::NativeScriptRequired);
    }
    let first = segments[0].language;
    let detected = if segments.iter().all(|s| s.language == first) { first }
        else if segments.iter().all(|s| matches!(s.language, "en"|"hi")) { "hi-en" }
        else { "mixed" };
    Ok(Plan { language: detected, segments })
}

/// A heuristic transcript label, not an acoustic confidence prediction.
/// Shared scripts default to Hindi/Bengali absent distinctive cues.
/// A regional/English mix reports the regional language; multiple regional
/// scripts remain unlabeled. AgentOS may override this tentative label.
pub fn transcript_language(text: &str) -> Option<&'static str> {
    if text.contains('ৰ') || text.contains('ৱ') { return Some("as"); }
    let routed = plan(text, None).ok()?;
    match routed.language {
        "mixed" => {
            let mut languages = routed.segments.iter().filter(|s| s.language != "en").map(|s| s.language);
            let first = languages.next()?;
            languages.all(|l| l == first).then_some(first)
        },
        other => Some(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_supported_scripts_and_preserves_text() {
        for (code, sentence) in [
            ("en", "Thank you for calling Neway."),
            ("hi", "नमस्ते, आपको कौन सी टेबल चाहिए?"),
            ("mr", "नमस्कार, तुम्हाला कोणती टेबल हवी आहे?"),
            ("bn", "নমস্কার, আপনাকে কীভাবে সাহায্য করতে পারি?"),
            ("gu", "નમસ્તે, તમને કેવી રીતે મદદ કરી શકું?"),
            ("kn", "ನಮಸ್ಕಾರ, ನಿಮಗೆ ಹೇಗೆ ಸಹಾಯ ಮಾಡಲಿ?"),
            ("ml", "നമസ്കാരം, എങ്ങനെ സഹായിക്കാം?"),
            ("or", "ନମସ୍କାର, ଆପଣଙ୍କୁ କିପରି ସାହାଯ୍ୟ କରିବି?"),
            ("pa", "ਸਤ ਸ੍ਰੀ ਅਕਾਲ, ਤੁਹਾਨੂੰ ਕੀ ਚਾਹੀਦਾ ਹੈ?"),
            ("ta", "வணக்கம், உங்களுக்கு என்ன உதவி வேண்டும்?"),
            ("te", "నమస్కారం, మీకు ఏమి సహాయం కావాలి?"),
        ] {
            let p = plan(sentence, None).unwrap();
            assert_eq!(p.language, code, "{sentence}");
            assert_eq!(p.segments.iter().map(|s| s.text.as_str()).collect::<String>(), sentence);
        }
    }
    #[test]
    fn script_mixed_preserves_original_order_and_text() {
        let input = "नमस्ते, OT table की कीमत ₹1,40,000 है।";
        let p = plan(input, Some("hinglish")).unwrap();
        assert_eq!(p.language, "hi-en");
        assert_eq!(p.segments.iter().map(|s|s.language).collect::<Vec<_>>(), ["hi","en","hi"]);
        assert_eq!(p.segments.iter().map(|s|s.text.as_str()).collect::<String>(), input);
        assert_eq!(plan("வணக்கம், OT table வேண்டும்.",Some("ta-IN")).unwrap().language,"mixed");
    }
    #[test]
    fn unsupported_and_roman_only_fail_closed() {
        assert_eq!(plan("নমস্কাৰ",None),Err(LanguageError::Unsupported));
        assert_eq!(plan("नमस्ते",Some("sa")),Err(LanguageError::Unsupported));
        assert_eq!(plan("مرحبا",None),Err(LanguageError::Unsupported));
        assert_eq!(plan("Bonjour",Some("fr")),Err(LanguageError::Unsupported));
        assert_eq!(plan("Mujhe OT table chahiye",None),Err(LanguageError::NativeScriptRequired));
        assert_eq!(plan("vanakkam",Some("ta")),Err(LanguageError::NativeScriptRequired));
        assert_eq!(plan("வணக்கம்",Some("hi")),Err(LanguageError::Mismatch));
    }
}
