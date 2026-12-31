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


    def test_tidy_job_is_required_and_strict(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        job = re.search(r"(?m)^  tidy-x64:\n(.*?)(?=^  [a-z][\w-]*:)", workflow, re.S)
        self.assertIsNotNone(job)
        self.assertIn("tidy-x64", GATE.REQUIRED)
        self.assertIn("xmake tidy --strict -j 4 -y", job[1])
        self.assertIn("if ($LASTEXITCODE) { exit $LASTEXITCODE }", job[1])
        self.assertNotRegex(job[1], r"(?m)^\s+(?:if|continue-on-error):")
        self.assertNotIn("--files", job[1])
        self.assertIn("cache-llvm-toolchain: 'true'", job[1])
        action = (ROOT / ".github/actions/setup-build-cache/action.yml").read_text(encoding="utf-8")
        llvm = re.search(r"(?m)^    - name: Cache Xmake-managed LLVM\n(.*?)(?=^    - name:)", action, re.S)
        self.assertIsNotNone(llvm)
        self.assertIn("steps.sdk-dir.outputs.path }}/l/llvm", llvm[1])
        self.assertIn("xmake/lint/llvm.lua", llvm[1])
        self.assertNotIn("librime-revision", llvm[1])

    def test_sdk_cache_is_success_only_and_dependency_scoped(self):
        action = (ROOT / ".github/actions/setup-build-cache/action.yml").read_text(encoding="utf-8")
        # The setup-xmake package-cache post action runs even on failure.
        # Use the official combined cache action (post-if: success()) instead.
        self.assertNotRegex(action, r"(?m)^\s+package-cache:\s*true\s*$")
        sdk = re.search(r"(?m)^    - name: Cache installed Xmake packages\n(.*?)(?=^    - name:)", action, re.S)
        self.assertIsNotNone(sdk)
        block = sdk[1]
        self.assertRegex(block, r"uses: actions/cache@[a-f0-9]{40}")
        self.assertNotIn("save-always:", block)
        self.assertNotIn("restore-keys:", block)
        self.assertIn("steps.sdk-dir.outputs.path", block)
        key = re.search(r"(?m)^        key: (.+)$", block)[1]
        for component in ("weasel-sdk-v2-", "runner.os", "runner.arch", "inputs.sdk-lane",
                          "inputs.librime-revision", "steps.toolchain.outputs.fingerprint", "xmake/packages.lua"):
            self.assertIn(component, key)
        self.assertNotIn("'xmake.lua'", key)
        self.assertNotIn("plum", key)
        for recipe in ("librime-sdk.lua", "librime_head.lua", "wil.lua", "winsparkle-sdk.lua"):
            self.assertIn("xmake/packages/" + recipe, key)
        version = re.search(r"xmake-version: '([^']+)'", action)[1]
        self.assertIn("xmake" + version + "-", key)
        # Keep test dependencies in the hashed recipe, not the root build file.
        root = (ROOT / "xmake.lua").read_text(encoding="utf-8")
        packages = (ROOT / "xmake/packages.lua").read_text(encoding="utf-8")
        for dependency in ("boost", "gtest"):
            self.assertNotIn(f'add_requires("{dependency} ', root)
            self.assertIn(f'add_requires("{dependency} ', packages)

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
