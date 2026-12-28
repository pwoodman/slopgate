"""Offline tests for the Qwen pilot. No downloads, optional packages or GPU required."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "paired"))
from cases import grade
from routing import hint, parse, route
from scoped_edit import accept, outcomes, parse_edit


class ScopedEdit(unittest.TestCase):
    def test_name_and_indentation(self):
        def read(content, finish="stop"):
            return parse_edit(dict(message=dict(content=content), finish_reason=finish))
        fn = "def create(): return 1"
        method = "    @staticmethod\n    def create(): return 1"
        self.assertEqual(read("# function create\n"+fn), ("create", fn))
        self.assertEqual(read("# A.create\n"+method), ("A.create", method))
        self.assertEqual(read("# method A.create\n"+method), ("A.create", method))
        self.assertIsNone(read("# A.create\n"+method, "length"))
        self.assertIsNone(read("# ambiguous or create\n"+fn))
        self.assertIsNone(read(fn))

    def test_strict_improvement(self):
        before = {"a":"FAIL", "b":"ok", "c":"ERROR"}
        self.assertTrue(accept(before, dict(before, a="ok")))
        self.assertFalse(accept(before, dict(before, a="ok", b="FAIL", c="ok")))
        self.assertFalse(accept(before, {"a":"ok","b":"ok"}))
        self.assertFalse(accept(before, before))
        log = "test_a (T.a) ... ok\ntest_b (T.b) ... FAIL\nRan 2 tests\nFAILED (failures=1)"
        result = dict(count=2, exit=1, green=False, log=log)
        self.assertEqual(outcomes(result, 2), {"T.a":"ok","T.b":"FAIL"})
        self.assertFalse(outcomes(dict(result, log=log.replace("T.b", "T.a")), 2))
        self.assertFalse(outcomes(dict(result, log=log[:-1]), 2))



class Routing(unittest.TestCase):
    def test_unsupported(self):
        for extension in ["py", "md", "json", "cpp"]:
            self.assertIsNone(route("unity", {"a." + extension: ""}))
        for suite in ["bfcl", "tau", "livecodebench", "aider"]:
            self.assertIsNone(route(suite, {"foo.py": ""}))
        self.assertIsNone(route("knockout", {"api.py": ""}))

    def test_calls(self):
        for name in ["panel.cs", "car.prefab", "thing.gd", "app.ts"]:
            self.assertEqual(route("unity",{name:""}), ("probe",dict(kind="auto",target=name)))
        call=route("knockout",{"api.py":"","tests/test_calc.py":""})
        self.assertEqual(call[1]["argv"], "python -m unittest discover -s tests".split())
        self.assertEqual(call[1]["function"],"calc")
        self.assertEqual(route("repobench",{"related.py":""})[1],{"path":"related.py"})

    def test_budget(self):
        body={"items":[{"candidate":"x"*1000} for _ in range(100)]}
        self.assertLess(len(hint("capability_map",body)),200)
        self.assertIn("independently",hint("probe",dict(total=0)))


class Format(unittest.TestCase):
    def test_no_answer_search(self):
        for text in ["answer 4","4\n5","FINAL: 4\nFINAL: 3","FINAL: 4\nmore","__import__('os')"]:
            self.assertEqual(parse("livecodebench",text)[1],"format")
        value,form=parse("livecodebench","calculation 4\nFINAL: 3")
        self.assertEqual((value,form),("3","field"))
        self.assertFalse(grade(dict(suite="livecodebench",expected=4),value))

    def test_typed(self):
        for text in ["'2'", "True", "[1,2]", "3.25"]:
            self.assertEqual(parse("livecodebench",text),(text,"direct"))
        self.assertFalse(grade(dict(suite="livecodebench",expected=1),"True"))
        self.assertEqual(parse("aider","def f(")[1],"invalid_source")
        self.assertEqual(parse("repobench","one\ntwo")[1],"format")
        self.assertEqual(parse("unity","not OK")[1],"format")


if __name__=="__main__":
    unittest.main()
