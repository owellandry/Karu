"""Prepare exactly the published model files; no microphone, no inference."""
import hashlib
import pathlib
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]
MODELS = ROOT / "models"
BASE = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/"
FILES = {
    "en-es-it-pt.tzf.gz": ("7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20", 32201841),
    "silero_vad.onnx.gz": ("4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13", 1936861),
}
MODELS.mkdir(exist_ok=True)
for name, (expected, size) in FILES.items():
    target = MODELS / name
    if target.exists() and target.stat().st_size == size and hashlib.sha256(target.read_bytes()).hexdigest() == expected:
        print("Validado:", name)
        continue
    part = target.with_suffix(".gz.part")
    sha, total = hashlib.sha256(), 0
    with urllib.request.urlopen(BASE + name + "?download=true", timeout=120) as src, part.open("wb") as out:
        while chunk := src.read(1024 * 1024):
            total += len(chunk)
            if total > size:
                raise RuntimeError("Tamaño inesperado: " + name)
            sha.update(chunk)
            out.write(chunk)
    if total != size or sha.hexdigest() != expected:
        raise RuntimeError("SHA-256 incorrecto: " + name)
    part.replace(target)
    print("Validado:", name)
