"""Pure retention policy regression tests."""
import unittest

from retention import preview


def snapshot(number, stamp, tag=None):
    return {
        "id": f"{number:064x}",
        "hostname": "vision-recovery",
        "paths": ["/vision-recovery-v1.json"],
        "tags": [f"vision-request-{number if tag is None else tag:032x}"],
        "time": stamp,
    }


class RetentionTest(unittest.TestCase):
    def plan(self, records, daily=1, weekly=1, monthly=1):
        return preview(records, "vision-recovery-v1.json", daily, weekly, monthly)

    def test_latest_in_each_occupied_utc_period_and_union(self):
        records = [
            snapshot(1, "2026-12-23T01:00:00Z"),
            snapshot(2, "2026-12-23T02:00:00Z"),
            snapshot(3, "2026-12-20T23:00:00-02:00"),
            snapshot(4, "2026-12-19T02:00:00Z"),
            snapshot(5, "2026-11-15T02:00:00Z"),
        ]
        result = self.plan(records, 2, 2, 2)
        self.assertEqual(result["keepIds"], [f"{i:064x}" for i in (2, 3, 4, 5)])
        self.assertEqual(result["outsidePolicyIds"], [f"{1:064x}"])

    def test_other_snapshots_and_ambiguous_request_are_never_candidates(self):
        records = [
            snapshot(1, "2026-12-23T00:00:00Z", 9),
            snapshot(2, "2026-12-23T01:00:00Z", 9),
            snapshot(3, "2026-12-23T02:00:00Z"),
            {**snapshot(4, "2026-12-23T03:00:00Z"), "tags": []},
            {**snapshot(5, "2026-12-23T04:00:00Z"), "hostname": "other"},
            {**snapshot(6, "2026-12-23T05:00:00Z"), "paths": ["/other"]},
        ]
        result = self.plan(records)
        self.assertEqual(result["excludedCount"], 3)
        self.assertEqual(result["keepIds"], [f"{i:064x}" for i in (3, 2, 1)])
        self.assertEqual(result["outsidePolicyIds"], [])

    def test_refuses_malformed_duplicate_and_oversized_inventory(self):
        valid = snapshot(1, "2026-12-23T00:00:00Z")
        for records in (
            [valid, valid], [{**valid, "time": "yesterday"}],
            [{**valid, "id": "short"}], [valid] * 1025, [None],
        ):
            with self.assertRaises(ValueError):
                self.plan(records)
        for count in (0, 366, True):
            with self.assertRaises(ValueError):
                self.plan([], count)
        self.assertEqual(self.plan(None)["eligibleCount"], 0)
