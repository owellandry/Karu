# Synthetic regression fixture

`es-mx-repeated.pcm.gz` is original synthetic speech generated locally with Piper 1.4.1, model
[`es_MX-claude-high`](https://huggingface.co/rhasspy/piper-voices/tree/b35e8d70c72a6e090b48d2886a80bce91d8a9593/es/es_MX/claude/high).
Model card identifies its training source and Apache-2.0 dataset license. Voice repo metadata is MIT.
Words: “Abre Google Chrome.”, “Abre Chrome.”, “No abras Google Chrome.”; separate synthesis of each phrase,
converted to mono 16 kHz signed 16-bit little-endian PCM with FFmpeg, 2 s of zero samples after each.
Compressed deterministically with gzip; SHA-256:
`e90e922df599ebd873f4fc6851947022891cc00a0f40b209807c772c23e2f4f8`.

No human or customer recordings are committed. CI replays this fixture, never activates the microphone, opens
Chrome, or sends screen/audio/text to a remote service.

The Windows CI also runs `Karu.exe --voice-draft-smoke`: it uses the real EDIT and production draft state to verify that successive unconfirmed phrases replace one another, that the latest visible draft is the only eligible confirmation, and that manual edits and obsolete session events are protected. No action is executed.
