"""Configuration merge preserves existing providers and unrelated plugins."""
import copy
import importlib.util
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[3]
spec = importlib.util.spec_from_file_location("setup_nvidia_opencode", ROOT / "install/setup_nvidia_opencode.py")
setup = importlib.util.module_from_spec(spec)
spec.loader.exec_module(setup)


class SetupTests(unittest.TestCase):
    def test_merge_preserves_unrelated_settings_and_replaces_only_slopgate_registration(self):
        install_root = Path("C:/Users/example/AppData/Local/slopgate")
        old = install_root / "old" / "opencode-v2"
        dest = install_root / "new"
        original = {"model": "local/old", "provider": {"other": {"x": 1}},
                    "mcp": {"servers": {"slopgate": {"command": ["old"]}, "other": {"type": "remote"}}},
                    "plugins": [str(old), "unrelated-plugin"]}
        saved = copy.deepcopy(original)
        result = setup.merge_config(original, dest, install_root)
        self.assertEqual(original, saved)
        self.assertEqual(result["provider"], saved["provider"])
        self.assertEqual(result["mcp"]["servers"]["other"], {"type": "remote"})
        self.assertEqual(result["plugins"], ["unrelated-plugin", (dest / "opencode-v2").as_posix()])
        self.assertEqual(result["model"], setup.REFERENCE)
        self.assertEqual(result["agents"]["title"]["model"], setup.REFERENCE)
        self.assertEqual(result["mcp"]["servers"]["slopgate"]["command"], [str(dest / "slopgate.exe"), "serve"])

    def test_different_existing_nvidia_provider_is_not_overwritten(self):
        root = Path("C:/local/slopgate")
        with self.assertRaises(ValueError):
            setup.merge_config({"providers": {"nvidia-nim-free": {"name": "custom"}}}, root / "v", root)


if __name__ == "__main__":
    unittest.main()
