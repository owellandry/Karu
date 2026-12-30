# Vendored TinyASR

Source: https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84
Commit: c2e03f26442ab2e4b9e14c3919a85eede2f86d84 (API version 10).
The upstream Cargo manifest, README, LICENSE, src/ and include/ files were copied without modification; each downloaded file was checked against its Git blob ID. This revision is Apache-2.0. The older 0.1.0 publication in crates.io advertises a different license and is not used.

Model: https://huggingface.co/TelegramMessenger/TinyASR/tree/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239 — Apache-2.0; see the upstream model card for YODAS v3 / CC BY 3.0 training-source attribution. Silero VAD is MIT, see docs/third-party.

No third-party trained weights were altered. Models are obtained at build preparation, verified by SHA-256, and embedded in the resulting executable. No download or network operation is performed by the voice module at runtime.
