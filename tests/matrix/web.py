"""Self-contained, loopback-only form and layout regression in three browser engines."""

from functools import partial
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import sys
from threading import Thread
from urllib.parse import parse_qs
from core import bench, replace, verify

HTML = """<!doctype html><html lang=en><head><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Notification settings</title>
<style>main{max-width:32rem;margin:auto;padding:12px}body{margin:0}
input{max-width:95%}label,input,button{display:block;margin:8px}
:focus-visible{outline:3px solid navy}
@media (prefers-reduced-motion: reduce){*{animation:none;transition:none}}</style>
</head><body><main><h1>Delivery settings</h1><form method=post>
<label for="wrong">Email</label><input type=email required id=email name=email>
<button type=submit>Save settings</button></form><p role=status></p>
<script>
const form = document.querySelector("form"), feedback=document.querySelector("[role=status]");
form.addEventListener("submit",async event=>{
 event.preventDefault(); feedback.textContent="Saving";
 try {
  const res=await fetch("/save",{method:"POST",body:new URLSearchParams(new FormData(form))});
  if(!res.ok) throw Error();feedback.textContent="Saved";
 }catch(e){ feedback.textContent="Try again"; }
});
</script></main></body></html>"""


def exercise(root, browser):
    from playwright.sync_api import sync_playwright, expect

    page_file = root / "settings.html"
    page_file.write_text(HTML)
    state = {"email": "", "attempt": 0}

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            import html

            document = page_file.read_text().replace(
                "name=email>",
                'name=email value="' + html.escape(state["email"], quote=True) + '">',
            )
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.end_headers()
            self.wfile.write(document.encode())

        def do_POST(self):
            state["attempt"] += 1
            data = parse_qs(
                self.rfile.read(int(self.headers["Content-Length"])).decode()
            )
            if state["attempt"] == 1:
                self.send_error(503)
                return
            state["email"] = data["email"][0]
            self.send_response(204)
            self.end_headers()

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            with sync_playwright() as pw:
                version = getattr(pw, browser)
                if not __import__("pathlib").Path(version.executable_path).exists():
                    raise FileNotFoundError(browser)
                instance = version.launch(headless=True)
                try:
                    page = instance.new_page(reduced_motion="reduce")
                    errors = []
                    page.on("pageerror", lambda e: errors.append(str(e)))
                    page.set_default_timeout(4500)
                    page.goto(f"http://127.0.0.1:{server.server_port}/")
                    verify(
                        page.get_by_label("Email").count() == 0,
                        "broken label unexpectedly works",
                    )
                    issues = bench.call(root, "probe", kind="html", target=HTML)
                    verify(
                        "missing_label_target" in issues["issues"],
                        "DOM missed missing label",
                    )
                    replace(root, "settings.html", 'for="wrong"', 'for="email"')
                    verify(
                        bench.call(
                            root, "probe", kind="html", target=page_file.read_text()
                        )["issue_count"]
                        == 0,
                        "DOM diagnostics after fix",
                    )
                    page.reload()
                    for width in (390, 768, 1280):
                        page.set_viewport_size({"width": width, "height": 800})
                        verify(
                            page.evaluate(
                                "document.documentElement.scrollWidth<=window.innerWidth"
                            ),
                            "horizontal overflow",
                        )
                    verify(
                        page.evaluate(
                            "matchMedia('(prefers-reduced-motion: reduce)').matches"
                        ),
                        "reduced motion unavailable",
                    )
                    verify(
                        page.evaluate(
                            "getComputedStyle(document.querySelector('button')).animationName==='none'"
                        ),
                        "animations enabled",
                    )
                    email = page.get_by_label("Email", exact=True)
                    page.keyboard.press("Tab")
                    expect(email).to_be_focused()
                    verify(
                        email.evaluate(
                            "e=>parseFloat(getComputedStyle(e).outlineWidth)>0"
                        ),
                        "no visible outline",
                    )
                    email.fill("invalid")
                    page.keyboard.press("Enter")
                    verify(not state["attempt"], "invalid value submitted")
                    email.fill("saved+tag@example.test")
                    page.keyboard.press("Tab")
                    button = page.get_by_role("button")
                    if browser == "webkit" and sys.platform == "darwin" and not button.evaluate(
                        "e => document.activeElement === e"
                    ):
                        # macOS may restrict Tab to text fields. Option+Tab
                        # includes controls. Never directly focus the button.
                        email.focus()
                        page.keyboard.press("Alt+Tab")
                    expect(button).to_be_focused()
                    page.keyboard.press("Enter")
                    expect(page.get_by_role("status")).to_have_text("Try again")
                    page.keyboard.press("Enter")
                    expect(page.get_by_role("status")).to_have_text("Saved")
                    page.reload()
                    expect(email).to_have_value("saved+tag@example.test")
                    verify(state["attempt"] == 2, "request count")
                    verify(not errors, "uncaught page exception")

                    return dict(
                        runtime=browser,
                        version=instance.version,
                        viewports=[390, 768, 1280],
                        requests=state["attempt"],
                    )
                finally:
                    instance.close()
        finally:
            server.shutdown()
            thread.join(timeout=3)


def jobs():
    return [
        ("browser", n, partial(exercise, browser=n))
        for n in ("chromium", "firefox", "webkit")
    ]
