"""The server may respond to concurrently dispatched JSON-RPC calls out of order."""
import unittest
from terminals import match_responses


class TerminalResponses(unittest.TestCase):
    def test_ids_identify_reordered_responses(self):
        frames = [{"id": 2, "result": {"isError": True}},
                  {"id": 1, "result": {"structuredContent": {"text": "alpha\nbeta"}}}]
        result = match_responses(frames, {1, 2})
        self.assertEqual(result[1]["result"]["structuredContent"]["text"], "alpha\nbeta")
        self.assertTrue(result[2]["result"]["isError"])

    def test_duplicate_and_missing_ids_are_rejected(self):
        for frames in ([{"id": 1}, {"id": 1}], [{"id": 1}], [{"id": 1}, {"id": 3}]):
            with self.subTest(frames=frames), self.assertRaises(ValueError):
                match_responses(frames, {1, 2})


if __name__ == "__main__":
    unittest.main()
