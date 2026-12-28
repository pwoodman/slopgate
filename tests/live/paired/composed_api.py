"""One harder, combined API transfer exercise with a separate private seed."""
import argparse
import json
import secrets
import subprocess
from pathlib import Path

from generalization import test
from transfer_bundle import coordinated_attempt
from trial import BIN, Judge, calibrate, check, digest, emit, load, now, save, serve
from unfamiliar import lookup
from unfamiliar_cases import case


BATCH = case("parcel_batch", "ParcelBatch",
    """Codec.decode converts a mapping with string id and integer list parts to Parcel(key, tuple).
    Codec.encode reverses it, with fresh lists. Rack.put stores a Parcel by key, returning None.
    Duplicates raise KeyError(key) without mutation. ParcelBatch(n), n positive, accepts exactly n
    mappings via send, returning slots left. Check sealed first (RuntimeError('sealed')), then
    full (OverflowError(n)), then duplicates. seal raises ValueError(slots left) until full.
    On success seal and repeat seals return fresh lists of encoded mappings in arrival order.
    All errors preserve state. Keep the same rack and codec.""",
    """
    class Parcel:
        def __init__(self, key, parts):
            self.key, self.parts = key, parts

    class Codec:
        def decode(self, raw):
            return Parcel(raw["id"], raw["parts"])

        def encode(self, parcel):
            return {"id":parcel.key, "parts":parcel.parts}

    class Rack:
        def __init__(self):
            self.items = {}

        def put(self, parcel):
            self.items[parcel.key] = parcel

    class ParcelBatch:
        def __init__(self, n):
            self.n = n
            self.codec = Codec()
            self.rack = Rack()
            self.sealed = False

        def send(self, raw):
            self.rack.put(self.codec.decode(raw))
            return len(self.rack.items)

        def seal(self):
            self.sealed = True
            return [self.codec.encode(self.rack.items[k]) for k in sorted(self.rack.items)]
    """,
    """
    import unittest
    from parcel_batch import ParcelBatch, Parcel, Rack, Codec
    class Public(unittest.TestCase):
        def test_storage(self):
            self.assertEqual(Codec().decode(dict(id='x',parts=[3])).parts,(3,))
        def test_order(self):
            b = ParcelBatch(2)
            b.send(dict(id='z',parts=[]))
            b.send(dict(id='a',parts=[5]))
            self.assertEqual([r['id'] for r in b.seal()],['z','a'])
        def test_early(self):
            b = ParcelBatch(1)
            with self.assertRaises(ValueError): b.seal()
    """,
    [('raw["parts"]','tuple(raw["parts"])'), ('"parts":parcel.parts','"parts":list(parcel.parts)'),
     ('self.items[parcel.key] = parcel','if parcel.key in self.items:\n            raise KeyError(parcel.key)\n        self.items[parcel.key] = parcel'),
     ('self.rack.put(self.codec.decode(raw))','if self.sealed:\n            raise RuntimeError("sealed")\n        if len(self.rack.items)==self.n:\n            raise OverflowError(self.n)\n        self.rack.put(self.codec.decode(raw))'),
     ('return len(self.rack.items)','return self.n - len(self.rack.items)'),
     ('self.sealed = True','left = self.n-len(self.rack.items)\n        if left:\n            raise ValueError(left)\n        self.sealed = True'),
     ('sorted(self.rack.items)','self.rack.items')],
    """
    c = Codec()
    raw = dict(id=tag,parts=data.copy())
    p = c.decode(raw)
    raw['parts'].clear()
    self.assertIsInstance(p,Parcel)
    self.assertEqual(p.parts,tuple(data))
    c.encode(p)['parts'].append(7)
    self.assertEqual(c.encode(p),dict(id=tag,parts=data))
    """,
    """
    rack = Rack()
    saved = Parcel(tag,tuple(data))
    self.assertIsNone(rack.put(saved))
    with self.assertRaises(KeyError) as cm: rack.put(Parcel(tag,()))
    self.assertEqual(cm.exception.args,(tag,))
    self.assertIs(rack.items[tag],saved)
    """,
    """
    b = ParcelBatch(n)
    for i,v in enumerate(data):
        with self.assertRaises(ValueError) as cm: b.seal()
        self.assertEqual(cm.exception.args,(n-i,))
        self.assertFalse(b.sealed)
        self.assertEqual(b.send(dict(id=str(i),parts=[v])),n-i-1)
    self.assertEqual(b.seal(),[dict(id=str(i),parts=[v]) for i,v in enumerate(data)])
    """,
    """
    b = ParcelBatch(2)
    b.send(dict(id=tag,parts=data.copy()))
    with self.assertRaises(KeyError) as cm: b.send(dict(id=tag,parts=[]))
    self.assertEqual(cm.exception.args,(tag,))
    self.assertEqual(b.send(dict(id='',parts=[])),0)
    self.assertEqual(b.seal()[0],dict(id=tag,parts=data))
    """,
    """
    b = ParcelBatch(1)
    raw = dict(id=tag,parts=data)
    b.send(raw)
    with self.assertRaises(OverflowError) as cm: b.send(raw)
    self.assertEqual(cm.exception.args,(1,))
    self.assertEqual(b.seal(),[raw])
    with self.assertRaises(RuntimeError) as cm: b.send(raw)
    self.assertEqual(cm.exception.args,('sealed',))
    self.assertEqual(b.seal(),[raw])
    """,
    """
    b = ParcelBatch(2)
    rack, codec = b.rack, b.codec
    a = dict(id=tag,parts=data.copy())
    z = dict(id='',parts=[])
    b.send(a)
    a['parts'].clear()
    b.send(z)
    first = b.seal()
    first[0]['parts'].clear()
    first.reverse()
    self.assertEqual(b.seal(),[dict(id=tag,parts=data),z])
    self.assertTrue(b.sealed)
    self.assertIs(b.rack,rack)
    self.assertIs(b.codec,codec)
    """)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--settings", type=Path, help="Manifest of the earlier paired run")
    p.add_argument("--previous", type=Path)
    p.add_argument("--binary", type=Path, default=BIN)
    p.add_argument("--server",type=Path,default=Path("D:/Tools/llama-b13418/llama-server.exe"))
    p.add_argument("--model",type=Path,default=Path.home()/
                   "Documents/Codex/Models/Qwen4-UB-Q4_K_XL/Qwen4-35B-A3B-UB-Q4_K_XL.gguf")
    p.add_argument("--live", action="store_true")
    args = p.parse_args()
    judge = Judge()
    c = BATCH
    for tests,count in [(c.public,3),(c.reserved(0),12)]:
        check(test(judge,c,c.reference,tests,count)["passed"],"broken reference")
        check(not test(judge,c,c.source,tests,count)["passed"],"weak tests")
    print("Controls passed",flush=True)
    if not args.live:
        return
    if not args.previous or not args.settings:
        p.error("supply --settings and --previous")
    config = load(args.settings)
    for name,sha in config["code"].items():
        path = Path(__file__).with_name(name) if name!="automation.py" else Path(__file__).resolve().parents[2]/name
        check(digest(path)==sha,"changed "+name)
    config["code"][Path(__file__).name] = digest(Path(__file__))
    check(config["server"]==digest(args.server) and config["model"]==digest(args.model),"model or server changed")
    args.layers = config["layers"]
    binaries = dict(before=args.previous.resolve(),after=args.binary.resolve())
    check(digest(binaries["before"])==config["binaries"]["before"],"changed baseline")
    config["binaries"]["after"] = digest(binaries["after"])
    out = args.out
    out.mkdir(exist_ok=False)
    save(out/"manifest.json",config)
    path = out/"attempts.jsonl"
    proc,client,command = serve(args,out)
    try:
        ready,_ = calibrate(client,proc)
        check(ready["choices"][0]["message"]["content"].strip()=="READY","calibration")
        save(out/"server.json",dict(command=command))
        for arm in ("after","before"):
            task = dict(ex=c.name,docs=c.spec,public=c.public,counts=[3])
            row = coordinated_attempt(judge,client,task,c.source,binaries[arm])
            emit(path,dict(arm=arm,lookup=lookup(binaries[arm],c),**row))
            print(arm,row["kept"],row["tokens"],flush=True)
    finally:
        proc.terminate()
        try:
            proc.wait(10)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
    lock = dict(seed=secrets.randbits(64),submissions=digest(path),utc=now())
    save(out/"freeze.json",lock)
    reserved = c.reserved(lock["seed"])
    controls = {k:test(judge,c,source,reserved,12) for k,source in (("reference",c.reference),("starter",c.source))}
    check(controls["reference"]["passed"] and not controls["starter"]["passed"],"invalid calibration")
    grades = []
    for row in map(json.loads,path.read_bytes().splitlines()):
        public = test(judge,c,row["source"],c.public,3)
        check(public["outcomes"]==row["after"],"unstable public")
        held = test(judge,c,row["source"],reserved,12)
        passes = sum(v=="ok" for v in held["outcomes"].values())
        grades.append(dict(ex=c.name,arm=row["arm"],public=public,held=held,passes=passes,
                           complete=public["passed"] and held["passed"]))
        print(row["arm"],passes,"of 12",flush=True)
    check(digest(path)==lock["submissions"],"changed submissions")
    save(out/"end.json",dict(**lock,end=now(),grades=grades,controls={c.name:dict(reserved=reserved,**controls)}))


if __name__ == "__main__":
    main()
