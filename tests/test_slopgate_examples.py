import io
import json
import sys
import unittest
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "install"))
from slopgate_examples import check_examples


def quote(amount, member):
    if member:
        return 15
    return amount


def translate(args, expected):
    amount, member = args
    yield (amount + 1, member), expected + 1


class Examples(unittest.TestCase):
    def test_unique_suggestion_uses_all_cases_without_executing_a_patch(self):
        def area(width, height):
            return width + height
        def pick(x, y, z):
            return x
        def negative(x):
            return x == 0
        for fn, cases, expected in [
            (area, [((3, 4), 12), ((4, 4), 16)], "return width * height"),
            (area, [((3, 4), 12)], None),
            (area, [((3, 4), 12), ((4, 4), 16), ((3, 7), 99)], None),
            (pick, [((1, 2, 2), 2), ((1, 3, 3), 3)], None),
            (pick, [((1, 2, 2), 2), ((1, 3, 4), 3)], "return y"),
            (negative, [((0,), False), ((1,), True)], "return x != 0"),
        ]:
            with self.subTest(fn=fn, cases=cases):
                with redirect_stdout(io.StringIO()) as stream, self.assertRaises(AssertionError):
                    check_examples(fn, cases)
                record = json.loads(stream.getvalue().removeprefix("SLOPGATE_EXAMPLES "))
                self.assertEqual(record["candidate"], expected)

    def test_variation_breaks_overfit_and_locates_branch(self):
        seeds = [((20, True), 15), ((20, False), 20)]
        saved = []
        for _ in range(2):
            with redirect_stdout(io.StringIO()) as stream:
                with self.assertRaisesRegex(AssertionError, r"Counterexample: quote\(21, True\) expected 16"):
                    check_examples(quote, seeds, vary=translate)
            saved.append(stream.getvalue())
        self.assertEqual(saved[0], saved[1])
        trace = json.loads(saved[0].removeprefix("SLOPGATE_EXAMPLES "))
        self.assertEqual(trace["count"], 4)
        failed, contrast, other = trace["rows"]
        self.assertEqual(failed["line"], quote.__code__.co_firstlineno + 2)
        self.assertEqual(failed["path"], [failed["line"] - 1, failed["line"]])
        self.assertEqual(failed["line"], contrast["line"])
        self.assertNotEqual(other["line"], failed["line"])

    def test_strict_types_and_invalid_expectations(self):
        with redirect_stdout(io.StringIO()):
            with self.assertRaisesRegex(AssertionError, "expected True, observed 1"):
                check_examples(lambda x: x, [((1,), True)])
        for cases in ([], [((3,), 1), ((3,), True)], [((2**60,), 0)], [(("secret",), 0)]):
            with self.assertRaises(ValueError):
                check_examples(quote, cases)
        with self.assertRaisesRegex(ValueError, "at most three"):
            check_examples(quote, [((2, False), 2)], vary=lambda a, b: [(a, b)] * 4)

    def test_restores_the_previous_trace_on_exception(self):
        previous = sys.gettrace()
        def hook(*args):
            return None
        try:
            sys.settrace(hook)
            with self.assertRaises(ZeroDivisionError):
                check_examples(lambda x: 1 // x, [((0,), 2)])
            self.assertIs(sys.gettrace(), hook)
        finally:
            sys.settrace(previous)


if __name__ == "__main__":
    unittest.main()
