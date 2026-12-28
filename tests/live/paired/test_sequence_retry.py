"""Check public counterexamples and budget enforcement without a model server."""
import unittest

from generalization import explore, suites, test as run_suite
from order_replay import alternatives
from sequence_cases import LANE, METER
from transfer_bundle import coordinated_attempt
from trial import BIN, Judge


class Script:
    def __init__(self, *replies):
        self.replies = iter(replies)
        self.limits = []

    def ask(self, messages, tools, limit, *args, **kwargs):
        self.limits.append(limit)
        return dict(choices=[dict(finish_reason="stop", message=dict(content=next(self.replies)))],
                    usage=dict(completion_tokens=100, total_tokens=200))


class Retry(unittest.TestCase):
    def test_order_search_is_bounded_and_preserves_ties(self):
        edits = [("A.f", "def f(self, x):\n    return '>' if x <= 1 else 'x'  # <"),
                 ("A.g", "def g(self, x):\n    return x > 0")]
        first, second = alternatives(edits)
        self.assertEqual(first[1][0][1], edits[0][1].replace("<=", ">="))
        self.assertEqual(first[1][1], edits[1])
        self.assertEqual(second[1][0], edits[0])
        self.assertEqual(second[1][1][1], edits[1][1].replace(">", "<"))
        self.assertEqual(alternatives(edits * 2), [])

    def test_rollback_explains_lost_assertion(self):
        wrong = ("# edit: Lane.waiting\ndef waiting(self):\n    return tuple(k for k, r in self.jobs)\n"
                 "# edit: Lane.pull\ndef pull(self):\n    if self.jobs:\n        return self.jobs.pop(0)[0]")
        right = wrong.replace("pop(0)", "pop()")
        row = coordinated_attempt(Judge(), Script(wrong, right),
                                  dict(ex=LANE.name, docs=LANE.spec, public=LANE.public, counts=[3]),
                                  LANE.source, BIN)
        first, second = row["turns"]
        self.assertFalse(first["kept"])
        self.assertEqual(second["request"][-2]["content"], wrong)
        self.assertIn("test_priority", second["request"][-1]["content"])
        self.assertIn("test_waiting", second["request"][-1]["content"])
        self.assertTrue(second["kept"])

    def test_green_is_challenged_with_remaining_budget(self):
        judge = Judge()
        source = METER.reference.replace("n + active > 6", "(active and n + active > 6)")
        public = run_suite(judge, METER, source, *suites(METER, 7)["development"])
        self.assertTrue(public["passed"])
        row = dict(source=source, kept=True, after=public["outcomes"], tokens=1500, seconds=0,
                   turns=[dict(response=dict(usage=dict(completion_tokens=1050)))])
        client = Script("# edit: Meter.record\ndef record(self, n):\n"
                        "    active = self.status()[1]\n    if n <= 0 or n + active > 6:\n"
                        "        raise ValueError(n)\n    if active:\n        self.groups[-1].append(n)\n"
                        "    else:\n        self.groups.append([n])\n    return self.status()")
        # The reference's condition is a guard against overfilling an empty group.
        explore(judge, METER, client, BIN, row)
        self.assertEqual(client.limits, [750])
        self.assertFalse(row["exploration"]["passed"])
        self.assertEqual(set(row["exploration_after"].values()), {"ok"})
        prompt = row["turns"][1]["request"][-1]["content"]
        self.assertIn("after [7]", prompt)
        self.assertNotIn("Reserved", prompt)


if __name__ == "__main__":
    unittest.main(verbosity=2)
