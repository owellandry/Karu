// No network in cargo build. Verify both pinned model blobs before embedding.
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read};
fn main() {
    for (name, expected, size) in [
        (
            "models/en-es-it-pt.tzf.gz",
            "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
            32_201_841u64,
        ),
        (
            "models/silero_vad.onnx.gz",
            "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
            1_936_861u64,
        ),
    ] {
        println!("cargo:rerun-if-changed={name}");
        let mut f=File::open(name).unwrap_or_else(|_|panic!("Falta {name}. Ejecuta tools/preparar-modelos.ps1 (Windows) o tools/preparar-modelos.py"));
        assert_eq!(
            f.metadata().unwrap().len(),
            size,
            "Tamaño de modelo incorrecto: {name}"
        );
        let mut digest = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
        }
        assert_eq!(
            format!("{:x}", digest.finalize()),
            expected,
            "SHA-256 incorrecto: {name}"
        );
    }
}
