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


    def test_delivery_outcomes_for_each_trigger(self):
        cases = [
            ("push", "kaitoulapin/weasel", "refs/tags/0.18.0-rabbit.8", "success", "skipped", "success"),
            ("push", "kaitoulapin/weasel", "refs/heads/rabbit-ime", "success", "skipped", "success"),
            ("workflow_dispatch", "kaitoulapin/weasel", "refs/heads/ci/verify", "success", "skipped", "skipped"),
            ("pull_request", "kaitoulapin/weasel", "refs/pull/1/merge", "skipped", "skipped", "skipped"),
            ("push", "rime/weasel", "refs/tags/0.18.0", "skipped", "success", "skipped"),
            ("push", "rime/weasel", "refs/heads/master", "skipped", "success", "skipped"),
            ("push", "other/weasel", "refs/heads/master", "skipped", "skipped", "skipped"),
        ]
        for event, repo, ref, delivery, upstream, rabbit in cases:
            planned = {"required-checks": "success", "validate-delivery": delivery,
                       "release": upstream, "rabbit-release": rabbit}
            with self.subTest(event=event, repo=repo, ref=ref):
                GATE.verify_delivery({j: {"result": v} for j, v in planned.items()}, event, repo, ref)
                for job, result in planned.items():
                    for invalid in {"success", "failure", "skipped", "cancelled"} - {result}:
                        results = {j: {"result": v} for j, v in planned.items()}
                        results[job]["result"] = invalid
                        with self.subTest(job=job, invalid=invalid), self.assertRaises(ValueError):
                            GATE.verify_delivery(results, event, repo, ref)

    def test_publication_conditions_override_implicit_success(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        for job in ("validate-delivery", "release", "rabbit-release"):
            with self.subTest(job=job):
                body = re.search(rf"^  {job}:\n(.*?)(?=^  [\w-]+:\n|\Z)", workflow, re.M | re.S)[1]
                condition = re.search(r"^    if: >-\n(.*?)(?=^    \w)", body, re.M | re.S)[1]
                self.assertIn("!cancelled()", condition)
                self.assertIn("needs.lint.result == 'success'", condition)
                self.assertIn("needs.required-checks.result == 'success'", condition)
                if job == "rabbit-release":
                    self.assertIn("needs.validate-delivery.result == 'success'", condition)
        self.assertIn("needs: [required-checks, validate-delivery, release, rabbit-release]", workflow)
        self.assertIn("run: python3 -B .github/scripts/check-ci-results.py --delivery", workflow)

if __name__ == "__main__":
    unittest.main()
