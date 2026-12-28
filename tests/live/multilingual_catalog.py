"""Prepare a pinned multilingual coding-task catalog without executing submissions.

Requires DuckDB. Downloaded prompts and tests remain local; test programs are never
sent to an agent. The selected tasks are common to all listed translations.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import gzip
import hashlib
import json
from pathlib import Path
import urllib.request

REV = "28441b6024e71d4a1c1c0f6bf171c935cd5a43f2"
LANGUAGES = ("adb", "clj", "cpp", "cs", "d", "dart", "elixir", "go", "hs",
             "java", "jl", "js", "lua", "ml", "php", "pl", "r", "rb",
             "rkt", "rs", "scala", "sh", "swift", "ts")
BASE = f"https://huggingface.co/datasets/nuprl/MultiPL-E/resolve/{REV}"
PY_REV = "b9453e8f1865df0a0057a1383767caa400acfbcf"
PY_URL = f"https://raw.githubusercontent.com/openai/human-eval/{PY_REV}/data/HumanEval.jsonl.gz"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    import duckdb

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--fetch", action="store_true")
    args = parser.parse_args()
    if args.out.exists():
        parser.error("use a fresh output path")
    args.cache.mkdir(parents=True, exist_ok=True)

    def download(lang):
        path = args.cache / f"{lang}.parquet"
        if not path.exists():
            if not args.fetch:
                raise FileNotFoundError(path)
            url = f"{BASE}/humaneval-{lang}/test-00000-of-00001.parquet"
            with urllib.request.urlopen(url, timeout=45) as response:
                data = response.read(5_000_001)
            if len(data) > 5_000_000 or data[:4] != b"PAR1" or data[-4:] != b"PAR1":
                raise ValueError(f"invalid parquet for {lang}")
            path.write_bytes(data)
        return lang, path

    with ThreadPoolExecutor(max_workers=4) as pool:
        paths = dict(pool.map(download, LANGUAGES))
    rows = {}
    hashes = {}
    expected = json.loads(Path(__file__).with_name("multilingual_hashes.json").read_text(encoding="utf8"))
    for lang, path in paths.items():
        hashes[lang] = digest(path.read_bytes())
        if hashes[lang] != expected.get(lang):
            raise ValueError(f"dataset hash mismatch for {lang}")
        relation = duckdb.read_parquet(str(path))
        rows[lang] = {row[0]: row for row in relation.project("name, prompt, tests").fetchall()}
    common = set.intersection(*(set(items) for items in rows.values()))
    if len(common) < 10:
        raise ValueError(f"only {len(common)} problems common to all languages")
    # Freeze selection independently of model scores; spread across the sorted catalog.
    ordered = sorted(common, key=lambda name: int(name.split("_")[1]))
    names = [ordered[i * (len(ordered) - 1) // 9] for i in range(10)]
    python_path = args.cache / "python.jsonl.gz"
    if not python_path.exists():
        if not args.fetch:
            raise FileNotFoundError(python_path)
        with urllib.request.urlopen(PY_URL, timeout=45) as response:
            python_path.write_bytes(response.read(2_000_000))
    python_rows = {int(row["task_id"].split("/")[1]): row for line in
                   gzip.decompress(python_path.read_bytes()).splitlines()
                   if (row := json.loads(line))}
    hashes["python"] = digest(python_path.read_bytes())
    if hashes["python"] != expected.get("python"):
        raise ValueError("dataset hash mismatch for python")
    report = {"source": BASE, "revision": REV, "dataset": "HumanEval translated by MultiPL-E",
              "selection": "10 evenly spaced common task IDs, chosen before evaluation",
              "difficulty": "not independently rated; HumanEval is not a near-impossible repository benchmark",
              "python_source": PY_URL, "python_revision": PY_REV,
              "languages": [*LANGUAGES, "python"], "task_ids": names, "files_sha256": hashes,
              "rows": [{"language": lang, "id": name, "prompt": rows[lang][name][1],
                        "tests": rows[lang][name][2], "status": "NOT_RUN"}
                       for lang in LANGUAGES for name in names] + [
                           {"language": "python", "id": name,
                            "prompt": python_rows[int(name.split("_")[1])]["prompt"],
                            "tests": python_rows[int(name.split("_")[1])]["test"] + "\ncheck(" +
                                     python_rows[int(name.split("_")[1])]["entry_point"] + ")\n",
                            "status": "NOT_RUN"} for name in names]}
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf8")
    print(f"Prepared {len(report['rows'])} tasks across {len(report['languages'])} languages; "
          f"{len(common)} tasks were common. No model or tests executed.")


if __name__ == "__main__":
    main()
