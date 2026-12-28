# Security Policy

## Reporting

Do not publish API keys, access tokens, private voice samples, consent documents or exploitable security details in public issues.

For a private report, contact the repository owner through the GitHub account that maintains this project.

## Voice data

- Voice recordings and derived voice profiles are sensitive data.
- Collect only what is required for the requested feature.
- Obtain explicit speaker consent before creating a cloned voice.
- Keep tenant data isolated.
- Do not log raw audio or transcripts by default.
- Provide documented retention and deletion controls before production release.

## Secrets

Never commit environment files, API keys, provider credentials, signing keys or customer data. Use environment variables or a secrets manager in hosted deployments.
