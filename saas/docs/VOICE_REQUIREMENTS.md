# Voice and Language Requirements

## Primary market

India-first conversational speech, initially optimized for customer support, sales and receptionist workflows.

## Required language modes

| Mode | Meaning | Initial priority |
|---|---|---:|
| Auto | Detect and switch language naturally | P0 |
| Hindi (hi-IN) | Natural Hindi speech and recognition | P0 |
| Indian English (en-IN) | Indian pronunciation and cadence | P0 |
| Hinglish (hi-en-IN) | Natural Hindi-English code-switching | P0 |
| Other Indian languages | Expand after evaluation | P2 |

## TTS quality requirements

Evaluate:
- pronunciation of Hindi names, places, dates, currency and numbers;
- Indian English accent and intelligibility;
- natural code-switching without awkward pauses;
- prosody, emphasis, question intonation and conversational warmth;
- consistency across short and long utterances;
- streaming first-audio latency;
- voice identity consistency;
- intelligibility over telephone-band audio.

## STT quality requirements

Evaluate word error rate and semantic accuracy separately for Hindi, Indian English and Hinglish. Include noisy rooms, mobile microphones, regional accents, interruptions, numbers, names and product vocabulary.

## Voice cloning requirements

- Require explicit, recorded permission from the speaker.
- Store consent evidence and voice-sample provenance.
- Provide deletion and revocation workflows.
- Prevent public impersonation and deceptive use.
- Do not clone a third party from arbitrary uploaded audio without authorization.
- Apply tenant isolation and access control to voice profiles.

## Test phrases

1. "Namaste sir, aap kaise hain? Main SwarAI se bol rahi hoon."
2. "Your order is ready. Kya main delivery schedule confirm kar sakti hoon?"
3. "Aapko electric OT table chahiye ya electro-hydraulic model?"
4. "The total amount is one lakh forty thousand rupees, plus GST."
5. "Kal subah 11 baje delivery team aapke location par pahunch jayegi."

Use the same text, voice intent and audio conditions across candidate engines.

## Acceptance gates

Do not promote a model to production based only on a demo. Require:
- reproducible benchmark on target hardware;
- licence and commercial-use review;
- documented model size and peak RAM;
- CPU/GPU utilisation and real-time factor;
- first-audio latency and streaming stability;
- native-speaker review for Hindi, Indian English and Hinglish;
- telephone audio evaluation.
