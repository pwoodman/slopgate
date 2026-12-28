"""Real OpenCode integration against a deterministic loopback model stub."""
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import tempfile
import threading
import unittest

try:
    import nvidia_scoped_holdout as trial
except (ImportError, FileNotFoundError):
    trial = None


@unittest.skipUnless(trial and trial.BINARY.is_file() and trial.runner.cli and trial.runner.cli.is_file(),
                     "requires the prepared OpenCode, release binary and WASI fixtures")
class OpenCodeMalformedToolTests(unittest.TestCase):
    def test_embedded_body_reaches_real_client_and_staged_mcp(self):
        case = next(c for c in trial.EXERCISES if c.name == "job_queue")
        args = {"method": "choose\nbody>\nbest = None\nfor index, (_, cost) in enumerate(jobs):\n"
                          "    if cost <= ceiling and (best is None or cost > jobs[best][1]):\n"
                          "        best = index\nreturn best",
                "also": [{"method": "take", "body": "index = choose(jobs, ceiling)\n"
                          "if index is None:\n    raise LookupError(ceiling)\nreturn jobs.pop(index)"}],
                "reason": "Preserve ordering and failure behavior across both functions"}
        calls = []
        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass
            def do_POST(self):
                payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                calls.append(payload)
                first = len(calls) == 1
                delta = ({"role": "assistant", "tool_calls": [{"index": 0, "id": "call_1", "type": "function",
                           "function": {"name": "patch_lines", "arguments": json.dumps(args)}}]} if first
                         else {"role": "assistant", "content": "Completed."})
                finish = "tool_calls" if first else "stop"
                chunks = [{"id": "stub", "object": "chat.completion.chunk", "created": 1, "model": trial.MODEL,
                           "choices": [{"index": 0, "delta": delta, "finish_reason": None}]},
                          {"id": "stub", "object": "chat.completion.chunk", "created": 1, "model": trial.MODEL,
                           "choices": [{"index": 0, "delta": {}, "finish_reason": finish}],
                           "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}}]
                data = ("".join("data: " + json.dumps(c) + "\n\n" for c in chunks) + "data: [DONE]\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            with tempfile.TemporaryDirectory() as directory:
                row = trial.attempt(case, "mcp", Path(directory),
                                    f"http://127.0.0.1:{server.server_port}/v1", "synthetic", trial.CachedJudge())
                self.assertGreaterEqual(len(calls), 2)
                self.assertIn("patch_lines", row["calls"])
                self.assertEqual(row["status"], "PASS", row)
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    unittest.main()
