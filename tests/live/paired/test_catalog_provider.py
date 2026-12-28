"""The CLI can report a rate limit as a retry and never emit a final error."""
import unittest
from catalog_python import provider_retries


class ProviderRetries(unittest.TestCase):
    def test_rate_limit_is_recorded_without_exposing_response(self):
        events = [{"type": "step_start"}, {"type": "retry", "attempt": 2,
                  "error": {"type": "provider.rate-limit", "status": 429,
                            "retryAfterMs": 30000, "response": {"body": "private"}}}]
        self.assertEqual(provider_retries(events), [{"type": "provider.rate-limit", "status": 429,
                         "retry_after_ms": 30000, "attempt": 2}])

    def test_missing_error_is_not_reported_as_success(self):
        self.assertEqual(provider_retries([{"type": "retry"}]),
                         [{"type": "unknown", "status": None, "retry_after_ms": None, "attempt": None}])
        self.assertEqual(provider_retries([{"type": "step_finish"}]), [])


if __name__ == "__main__":
    unittest.main()
