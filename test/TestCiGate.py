"""Regression checks for CI job coverage and the required-result gate."""

import importlib.util
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "ci_gate", ROOT / ".github/scripts/check-ci-results.py"
)
GATE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GATE)


class CiGateTest(unittest.TestCase):
    def results(self, experimental):
        results = {job: {"result": "success"} for job in GATE.REQUIRED}
        if not experimental:
            results[GATE.EXPERIMENTAL_JOB]["result"] = "skipped"
        return results

    def test_valid_result_for_both_plans(self):
        GATE.verify(self.results(True), True)
        GATE.verify(self.results(False), False)

    def test_each_required_job_cannot_fail_cancel_or_unexpectedly_skip(self):
        for experimental in (True, False):
            for job in GATE.REQUIRED:
                for invalid in ("failure", "cancelled", "skipped", "success"):
                    results = self.results(experimental)
                    if results[job]["result"] == invalid:
                        continue
                    with self.subTest(experimental=experimental, job=job, invalid=invalid):
                        results[job]["result"] = invalid
                        with self.assertRaises(ValueError):
                            GATE.verify(results, experimental)

    def test_missing_or_unknown_job_is_rejected(self):
        results = self.results(True)
        for job in GATE.REQUIRED:
            with self.subTest(job=job), self.assertRaises(ValueError):
                GATE.verify({key: val for key, val in results.items() if key != job}, True)
        with self.assertRaises(ValueError):
            GATE.verify({**results, "ipc-priority-benchmark": {"result": "failure"}}, True)

    def test_workflow_gate_covers_all_required_jobs(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        needs = re.search(r"^  required-checks:\n    name: [^\n]+\n    needs: \[([^\]]+)\]$",
                          workflow, re.MULTILINE)
        self.assertIsNotNone(needs)
        self.assertEqual({job.strip() for job in needs[1].split(",")}, GATE.REQUIRED)
        lanes = re.findall(r"^\s+sdk-lane: (\S+)\s*$", workflow, re.MULTILINE)
        self.assertEqual(len(lanes), len(set(lanes)), "Distinct workloads must not compete for one SDK cache")


if __name__ == "__main__":
    unittest.main()
