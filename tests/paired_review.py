"""Opt-in paired local review. Scores labels only. Never executes generated text."""
import argparse
import hashlib
import json
import tempfile
import time
import urllib.request
from pathlib import Path

from automation import check, session, write

CASES = [
    ("ts", "Can an untrusted request select a tenant without an authorization check?",
     "const tenant = req.query.tenantId;", "const tenant = requireMembership(user, req.query.tenantId);"),
    ("js", "Can the payload set the role directly?",
     "users.update(req.body);", "users.update({name:req.body.name});"),
    ("py", "Is certificate verification disabled?",
     "requests.get(url, verify=False)", "requests.get(url, verify=True)"),
    ("js", "Does this return a response body even on HTTP errors?",
     "const r=await fetch(url); return r.text();", "const r=await fetch(url); if(!r.ok) throw Error(); return r.text();"),
    ("ts", "Can tenants with the same invoice ID share a cache entry?",
     "function load(tenant,id){return redis.get(id)}", "function load(tenant,id){return redis.get(JSON.stringify([tenant,id]))}"),
    ("py", "Is tenant identity missing from the queued job?",
     "def submit(tenant, job_id):\n    enqueue(job_id)", "def submit(tenant, job_id):\n    enqueue(tenant, job_id)"),
    ("js", "Can the caller receive another owner's order?",
     "const order=db.findById(id); return order;", "const order=db.findById(id); return order.owner===user.id ? order : null;"),
    ("cs", "Does the frame callback repeatedly search the scene?",
     'void Update(){ target=GameObject.Find("Cam"); }', 'void Start(){ target=GameObject.Find("Cam"); } void Update(){ Tick(target); }'),
    ("cs", "Is the subscription missing its corresponding unsubscribe?",
     "void OnEnable(){ bus.Tick += Move; } void OnDisable(){ bus.Draw -= Paint; }",
     "void OnEnable(){ bus.Tick += Move; } void OnDisable(){ bus.Tick -= Move; }"),
    ("gd", "Is move_and_slide called from the render callback?",
     "func _process(delta):\n    move_and_slide()", "func _process(delta):\n    draw()\nfunc _physics_process(delta):\n    move_and_slide()"),
    ("ts", "Does teardown leave this owned material undisposed?",
     "const m=new THREE.MeshBasicMaterial(); function teardown(){ scene.clear(); }",
     "const m=new THREE.MeshBasicMaterial(); function teardown(){ m.dispose(); }"),
    ("js", "Will the scheduled frame remain pending after stop runs before the first frame?",
     "import * as T from 'three'; const id=requestAnimationFrame(draw); function stop(){}",
     "import * as T from 'three'; const id=requestAnimationFrame(draw); function stop(){cancelAnimationFrame(id)}"),
    ("py", "Is temporary assigned but never read?",
     "def render(x):\n    temporary=x+1\n    return x", "def render(x):\n    temporary=x+1\n    return temporary"),
    ("rs", "Is delta assigned but never read?",
     "fn offset(x:i32)->i32{let delta=x+1; x}", "fn offset(x:i32)->i32{let delta=x+1; delta}"),
    ("js", "Is certificate rejection explicitly disabled?",
     "const options={rejectUnauthorized:false};", "const options={rejectUnauthorized:true};"),
]


def ask(port, question, source, hints):
    prompt = ("Answer only YES or NO. Judge the shown code, assuming ordinary API semantics. "
              "Review hints may be wrong.\n" + source + "\n")
    if hints is not None:
        prompt += "Local review hints: " + json.dumps(hints) + "\n"
    prompt += question
    payload = dict(messages=[dict(role="user", content=prompt)], temperature=0, seed=43,
                   max_tokens=8, grammar='root ::= "YES" | "NO"',
                   chat_template_kwargs={"enable_thinking": False})
    start = time.monotonic()
    request = urllib.request.Request(f"http://127.0.0.1:{port}/v1/chat/completions",
        data=json.dumps(payload).encode(), headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=180) as response:
        data = json.load(response)
    label = data["choices"][0]["message"]["content"].strip()
    check(label in ("YES", "NO"), label)
    return dict(answer=label, tokens=data["usage"]["prompt_tokens"],
                seconds=round(time.monotonic()-start, 3))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--port", type=int, required=True)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    with urllib.request.urlopen(f"http://127.0.0.1:{args.port}/v1/models", timeout=10) as r:
        model = Path(json.load(r)["data"][0]["id"]).name
    rows = []
    report = dict(model=model, binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                  script_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(), rows=rows)
    for i, (ext, question, bad, good) in enumerate(CASES):
        for j, source in enumerate([bad, good]):
            path = "sample." + ext
            with tempfile.TemporaryDirectory() as d:
                root = Path(d)
                write(root, {path: source})
                with session(args.binary.resolve(), root) as (call, _, __):
                    hints = call("probe", kind="review", target=path)
            row = dict(pair=i, language=ext, expected=["YES", "NO"][j], hints=hints)
            arms = [("plain", None), ("assisted", hints)]
            for name, extra in arms[::-1] if (i+j)%2 else arms:
                row[name] = ask(args.port, question, source, extra)
            rows.append(row)
            args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
            print(len(rows), row["plain"]["answer"], row["assisted"]["answer"], flush=True)


if __name__ == "__main__":
    main()
