//! Conservative conversational delivery, not emotion recognition.
//! No speaker identity, demographic inference, model calls, or audio retention.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Delivery {
    #[default]
    Neutral,
    Calm,
    Clear,
    Concise,
    Warm,
    Empathetic,
}

impl Delivery {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "neutral" => Some(Self::Neutral), "calm" => Some(Self::Calm),
            "clear" => Some(Self::Clear), "concise" => Some(Self::Concise),
            "warm" => Some(Self::Warm), "empathetic" => Some(Self::Empathetic),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Neutral => "neutral", Self::Calm => "calm", Self::Clear => "clear",
            Self::Concise => "concise", Self::Warm => "warm", Self::Empathetic => "empathetic",
        }
    }

    pub(crate) fn speed(self, elevated_level: bool) -> f32 {
        match self {
            Self::Neutral => 1.0,
            Self::Calm if elevated_level => 0.90,
            Self::Calm => 0.94,
            Self::Clear => 0.90,
            Self::Concise => 1.10,
            Self::Warm => 1.02,
            Self::Empathetic => 0.94,
        }
    }

    pub(crate) fn instruction(self) -> &'static str {
        match self {
            Self::Neutral => "Use a natural, concise, professional conversational tone.",
            Self::Calm => "Respond calmly and respectfully. Acknowledge the issue, avoid arguing, and offer one concrete next step.",
            Self::Clear => "Explain in short, plain sentences. Ask one clarifying question only if needed.",
            Self::Concise => "Give the essential answer first; keep it brief and do not rush important information.",
            Self::Warm => "Be friendly and natural without exaggerating enthusiasm. Stay useful and concise.",
            Self::Empathetic => "Acknowledge the stated difficulty briefly and offer practical help without assuming feelings.",
        }
    }
}

pub(crate) fn enabled_from_env() -> Result<bool, swarai_core::SwarError> {
    match std::env::var("SWARAI_ADAPTIVE_DELIVERY").as_deref() {
        Ok("true") | Err(std::env::VarError::NotPresent) => Ok(true),
        Ok("false") => Ok(false),
        _ => Err(swarai_core::SwarError::InvalidRequest("SWARAI_ADAPTIVE_DELIVERY must be true or false".into())),
    }
}

pub(crate) fn select(text: &str) -> Delivery {
    // Match explicit phrases, not isolated words or demographics. Preserve
    // Devanagari combining marks; punctuation and whitespace mark boundaries.
    let normalized = text.to_lowercase().replace(['\'', '\u{2019}'], "");
    let cleaned: String = normalized.chars()
        .map(|c| if c.is_ascii_punctuation() || c == '।' { ' ' } else { c }).collect();
    let padded = format!(" {} ", cleaned.split_whitespace().collect::<Vec<_>>().join(" "));
    let has = |phrases: &[&str]| phrases.iter().any(|p| padded.contains(&format!(" {p} ")));
    // Negative/clarification cues outrank generic politeness.
    if has(&["very upset", "this is unacceptable", "not happy", "waste of time",
             "this is ridiculous", "stop wasting", "बहुत परेशान", "बिल्कुल गलत", "bahut pareshan"]) {
        Delivery::Calm
    } else if has(&["did not understand", "dont understand", "do not understand", "didnt understand",
                    "please repeat", "say again", "what do you mean", "samajh nahi", "समझ नहीं", "फिर से बताइए"]) {
        Delivery::Clear
    } else if has(&["not working", "disappointed", "having trouble", "still waiting",
                    "काम नहीं कर", "समस्या है", "kaam nahi", "दिक्कत"]) {
        Delivery::Empathetic
    } else if has(&["in a hurry", "please hurry", "quickly please", "short answer",
                    "only a minute", "jaldi batao", "जल्दी बताइए", "जल्दी करो"]) {
        Delivery::Concise
    } else if has(&["that is great", "very helpful", "excellent", "thank you", "बहुत अच्छा", "धन्यवाद", "bahut accha"]) {
        Delivery::Warm
    } else {
        Delivery::Neutral
    }
}

/// Local per-session amplitude reference. Loudness is not an emotion signal.
/// It merely adjusts an already text-supported calm delivery by a small amount.
#[derive(Default)]
pub(crate) struct LevelTracker {
    baseline: Option<f32>,
}

impl LevelTracker {
    pub(crate) fn observe(&mut self, pcm: &[i16]) -> bool {
        let mut square = 0.0f64;
        let mut count = 0usize;
        // Use active 20ms frames and 4x subsampling; at most one bounded
        // utterance is examined, with constant extra memory.
        for frame in pcm.chunks_exact(320) {
            let sum: f64 = frame.iter().step_by(4).map(|&x| {
                let x = f64::from(x) / 32768.0;
                x * x
            }).sum();
            if sum / 80.0 > 0.0001 {
                square += sum;
                count += 80;
            }
        }
        if count < 800 { return false; }
        let rms = (square / count as f64).sqrt() as f32;
        let high = self.baseline.is_some_and(|b| rms > b * 2.0 && rms > 0.08);
        self.baseline = Some(self.baseline.map_or(rms, |b| b * 0.85 + rms * 0.15));
        high
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_styles_are_bounded() {
        for name in ["neutral", "calm", "clear", "concise", "warm", "empathetic"] {
            let style = Delivery::parse(name).unwrap();
            assert_eq!(style.name(), name);
            assert!((0.85..=1.15).contains(&style.speed(false)));
        }
        assert!(Delivery::parse("angry").is_none());
    }
    #[test]
    fn explicit_text_cues_only() {
        assert_eq!(select("Thank you but I don't understand."), Delivery::Clear);
        assert_eq!(select("I am in a hurry!"), Delivery::Concise);
        assert_eq!(select("This is unacceptable."), Delivery::Calm);
        assert_eq!(select("समझ नहीं आया"), Delivery::Clear);
        assert_eq!(select("The table is not working."), Delivery::Empathetic);
        assert_eq!(select("I need an orthopaedic OT table."), Delivery::Neutral);
        assert_eq!(select("I am looking for excellence"), Delivery::Neutral);
    }
    #[test]
    fn levels_do_not_create_emotion_or_change_neutral_speed() {
        let mut tracker = LevelTracker::default();
        assert!(!tracker.observe(&vec![1000; 6400]));
        assert!(tracker.observe(&vec![6000; 6400]));
        assert_eq!(Delivery::Neutral.speed(true), 1.0);
        assert!(Delivery::Calm.speed(true) < Delivery::Calm.speed(false));
        assert!(!tracker.observe(&[0; 320]));
    }
}
