import tempfile
import unittest
from pathlib import Path

from coordinated import REGRESSION, digest, emit, resume_prefix, schedule


class CheckpointTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.out = Path(temp.name)
        self.completed = self.out/"completed"
        self.completed.mkdir()
        self.jobs = list(schedule(REGRESSION, [43, 137]))

    def add(self, index, job):
        case, seed, arm = self.jobs[job]
        temp = self.completed/"current.partial"
        emit(temp, dict(ex=case.name, seed=seed, arm=arm))
        return temp.rename(temp.with_name(f"{index:06d}-{digest(temp)}.json"))

    def test_interruption_resumes_at_next_complete_job(self):
        self.add(0, 0)
        self.add(1, 1)
        (self.completed/"current.partial").write_bytes(b'{"unfinished"')
        self.assertEqual(len(resume_prefix(self.out, self.jobs)), 2)
        self.assertEqual(len(self.jobs), 18)

    def test_gap_refused(self):
        self.add(1, 1)
        with self.assertRaisesRegex(RuntimeError, "checkpoint"):
            resume_prefix(self.out, self.jobs)

    def test_wrong_arm_refused(self):
        self.add(0, 1)
        with self.assertRaisesRegex(RuntimeError, "order"):
            resume_prefix(self.out, self.jobs)

    def test_changed_row_refused(self):
        self.add(0, 0).write_bytes(b"{}")
        with self.assertRaisesRegex(RuntimeError, "checkpoint"):
            resume_prefix(self.out, self.jobs)


if __name__ == "__main__":
    unittest.main()
