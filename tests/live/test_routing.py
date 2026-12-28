"""Launcher routing checks using the release executable, without a model."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import bench
import route_trial as trial


class Routing(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "project space"
        self.root.mkdir()
        self.env = {
            k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")
        }
        (self.root / "util.py").write_text("def add(a,b): return a+b\n")

    def route(self, force=None):
        return trial.launcher.choose_profile(bench.BINARY, self.root, self.env, force)

    def setup_project(self):
        tests = self.root / "tests"
        tests.mkdir()
        (tests / "test_util.py").write_text("import unittest\n")
        subprocess.run(
            [bench.BINARY, "--root", self.root, "init"],
            env=self.env,
            check=True,
            capture_output=True,
        )
        self.policy = json.loads((self.root / ".slopgate/policy.json").read_bytes())
        self.guard = self.root.parent / "allowed.json"
        self.env["SLOPGATE_POLICY"] = str(self.guard)
        self.set_commands([bench.COMMAND.split()])

    def set_commands(self, commands):
        self.policy["allowed_commands"] = commands
        self.guard.write_text(json.dumps(self.policy))

    def test_standalone_is_native_without_state(self):
        self.assertEqual(self.route(), "native")
        self.assertEqual(os.listdir(self.root), ["util.py"])
        config = {"permission": {"*": "deny"}}
        trial.launcher.register(config, bench.BINARY, self.root, "native")
        self.assertEqual(config, {"permission": {"*": "deny"}})

    def test_nested_checkout_is_general(self):
        (self.root.parent / ".git").mkdir()
        self.assertEqual(self.route(), "general")

    def test_repair_requires_trusted_approved_suite(self):
        self.setup_project()
        self.assertEqual(self.route(), "repair")
        self.set_commands([])
        self.assertEqual(self.route(), "general")
        self.set_commands([bench.COMMAND.split(), ["python", "-m", "pytest"]])
        self.assertEqual(self.route(), "general")
        self.env.pop("SLOPGATE_POLICY")
        self.assertEqual(self.route(), "general")

    def test_no_access_expansion(self):
        self.setup_project()
        config = {"permission": {"*": "deny"}, "plugin": ["keep"], "mcp": {"other": {}}}
        trial.launcher.register(config, bench.BINARY, self.root, self.route())
        self.assertEqual(config["permission"], {"*": "deny"})
        self.assertIn("other", config["mcp"])
        self.assertEqual(config["plugin"][0], "keep")
        self.assertTrue(config["plugin"][1].endswith("repair.mjs"))
        self.assertEqual(
            config["mcp"]["slopgate"]["environment"], {"SLOPGATE_PROFILE": "repair"}
        )

    def test_mixed_repo_and_overrides(self):
        self.setup_project()
        self.assertEqual(self.route("general"), "general")
        (self.root / "README.js").write_text("")
        self.assertEqual(self.route(), "general")
        self.assertEqual(self.route("repair"), "repair")

    def test_v2_direct_tools_and_directory_plugin(self):
        for profile in ("general", "repair"):
            config = {"plugins": ["keep"], "mcp": {"servers": {"other": {}}}}
            trial.launcher.register(config, bench.BINARY, self.root, profile, v2=True)
            servers = config["mcp"]["servers"]
            self.assertEqual(servers["other"], {})
            self.assertIs(servers["slopgate"]["codemode"], False)
            self.assertEqual(
                servers["slopgate"]["environment"], {"SLOPGATE_PROFILE": profile}
            )
            self.assertNotIn("enabled", servers["slopgate"])
            self.assertNotIn("plugin", config)
            self.assertEqual(config["plugins"][0], "keep")
            self.assertTrue((Path(config["plugins"][1]) / "index.js").is_file())
            self.assertNotIn("permissions", config)

    def test_v2_refuses_to_shadow_inline_registrations(self):
        existing = {"slopgate": {"command": ["keep"]}}
        for mcp in (existing, {"servers": existing}, {"servers": []}):
            config = {"mcp": mcp}
            before = json.dumps(config)
            with self.assertRaises(ValueError):
                trial.launcher.register(config, bench.BINARY, self.root, "general", v2=True)
            self.assertEqual(json.dumps(config), before)

    def test_broken_policy_fails_closed(self):
        self.setup_project()
        self.guard.write_text("{")
        with self.assertRaises(ValueError):
            self.route()


if __name__ == "__main__":
    unittest.main()
