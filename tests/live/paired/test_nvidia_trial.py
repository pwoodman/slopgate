"""Verify trial calibration and the fixed, key-isolating forwarding boundary."""
import http.client
import io
import json
import os
import unittest
from unittest.mock import patch

import nvidia_trial as trial


class Reply(io.BytesIO):
    def __init__(self, content, status=200):
        super().__init__(content)
        self.status = status
        self.headers = {"Content-Type": "application/json"}


class NvidiaTrialTests(unittest.TestCase):
    def test_each_selected_case_has_the_public_interaction_fixture(self):
        for case in trial.CASES:
            self.assertIn(trial.runner.suite[case - 24].name, trial.SCHEMES)

    def test_process_key_is_consumed_and_invalid_key_is_not_exposed(self):
        with patch.dict(os.environ, {"NVIDIA_API_KEY": "example-key-value"}):
            self.assertEqual(trial.read_nvidia_key(), "example-key-value")
            self.assertNotIn("NVIDIA_API_KEY", os.environ)
        with patch.dict(os.environ, {"NVIDIA_API_KEY": "sensitive\u2603"}):
            with self.assertRaises(ValueError) as error:
                trial.read_nvidia_key()
            self.assertNotIn("sensitive", str(error.exception))

    def test_calibration_requires_the_exact_tool_argument(self):
        def reply(value):
            return Reply(json.dumps({"model": trial.MODEL, "choices": [{"finish_reason": "tool_calls",
                "message": {"tool_calls": [{"function": {"name": "echo", "arguments": json.dumps({"value": value})}}]}}]}).encode())
        with patch.object(trial.urllib.request, "urlopen", return_value=reply("apple")):
            self.assertTrue(trial.calibrate("synthetic-key")["tool_call_correct"])
        with patch.object(trial.urllib.request, "urlopen", return_value=reply("orange")):
            self.assertFalse(trial.calibrate("synthetic-key")["tool_call_correct"])

    def test_proxy_rejects_wrong_key_and_model_and_forwards_only_fixed_endpoint(self):
        seen = []
        def fake_open(request, timeout):
            seen.append((request.full_url, request.get_header("Authorization"),
                         json.loads(request.data)["chat_template_kwargs"]))
            return Reply(b'{"ok":true}\n')
        proxy, secret = trial.create_proxy("synthetic-nvidia-key")
        def post(token, model):
            conn = http.client.HTTPConnection("127.0.0.1", proxy.server_port, timeout=5)
            body = json.dumps({"model": model})
            conn.request("POST", "/v1/chat/completions", body,
                         {"Authorization": "Bearer " + token, "Content-Type": "application/json"})
            response = conn.getresponse()
            status, data = response.status, response.read()
            conn.close()
            return status, data
        try:
            with patch.object(trial.urllib.request, "urlopen", side_effect=fake_open):
                self.assertEqual(post("bad", trial.MODEL)[0], 403)
                self.assertEqual(post(secret, "unexpected")[0], 400)
                status, body = post(secret, trial.MODEL)
                self.assertEqual(status, 200)
                self.assertNotIn(b"synthetic-nvidia-key", body)
                self.assertEqual(seen, [(trial.ENDPOINT, "Bearer synthetic-nvidia-key", trial.TEMPLATE)])
        finally:
            proxy.shutdown()
            proxy.server_close()


if __name__ == "__main__":
    unittest.main()
