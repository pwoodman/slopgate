"""Cache the local GGUF identity before starting any timed runs."""
import hashlib, json, sys
from pathlib import Path
from sources import D

def fingerprint(model):
    st=model.stat()
    with model.open("rb") as stream:
        sha=hashlib.file_digest(stream,"sha256").hexdigest().upper()
    if model.stat().st_mtime_ns != st.st_mtime_ns:
        raise RuntimeError("Model changed while hashing")
    D.mkdir(parents=True,exist_ok=True)
    (D/"model.json").write_text(json.dumps(dict(name=model.name,size=st.st_size,
        time=st.st_mtime_ns//100+116444736000000000,hash=sha),indent=2))

if __name__=="__main__":
    fingerprint(Path(sys.argv[1]))
