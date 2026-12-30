"""Score an offline Karu replay. Manifest references and results never leave the computer."""
import argparse
import json
import re
import statistics
import unicodedata

def words(text):
    return re.findall(r"\w+", unicodedata.normalize("NFC", text.casefold()))

def edit_distance(ref, hyp):
    previous = list(range(len(hyp) + 1))
    for i, a in enumerate(ref, 1):
        row = [i]
        for j, b in enumerate(hyp, 1):
            row.append(min(row[-1] + 1, previous[j] + 1, previous[j - 1] + (a != b)))
        previous = row
    return previous[-1]

def evaluate(manifest, result):
    sources = {item["label"]: item for item in manifest}
    groups = {}
    for sample in result["samples"]:
        source = sources[sample["label"]]
        group = groups.setdefault(source.get("kind", "samples"), {
            "errors": 0, "reference_words": 0, "decode_ms": [], "endpoint_ms": [], "rtf": [], "samples": []
        })
        hypothesis = " ".join(seg["text"] for seg in sample["segments"])
        reference = source["reference"]
        error = edit_distance(words(reference), words(hypothesis))
        group["errors"] += error
        group["reference_words"] += len(words(reference))
        group["decode_ms"].extend(seg["decode_ms"] for seg in sample["segments"])
        group["endpoint_ms"].extend(seg["estimated_vad_to_final_ms"] for seg in sample["segments"])
        group["rtf"].append(sample["rtf"])
        group["samples"].append({
            "label": sample["label"], "reference": reference, "hypothesis": hypothesis,
            "errors": error, "reference_words": len(words(reference)),
            "segments": len(sample["segments"]), "duration_s": sample["duration_s"],
            "rtf": sample["rtf"],
            "decode_ms": [round(seg["decode_ms"], 2) for seg in sample["segments"]],
            "vad_to_final_ms": [round(seg["estimated_vad_to_final_ms"], 2) for seg in sample["segments"]],
        })
    for group in groups.values():
        n = group["reference_words"]
        group["wer_percent"] = 100 * group["errors"] / n if n else None
        for key in ["decode_ms", "endpoint_ms", "rtf"]:
            values = group.pop(key)
            group[key + "_median"] = statistics.median(values) if values else None
            group[key + "_max"] = max(values) if values else None
    return {"model_load_ms": result["model_load_ms"], "model_memory": result["model_memory"],
            "final_memory": result["memory"], "concurrent_synthetic_frames": result["concurrent_synthetic_frames"],
            "groups": groups}

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("manifest")
    parser.add_argument("result")
    args = parser.parse_args()
    with open(args.manifest, encoding="utf-8") as m, open(args.result, encoding="utf-8") as r:
        print(json.dumps(evaluate(json.load(m), json.load(r)), ensure_ascii=False, indent=2))
