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

WORKFLOWS = ROOT / ".github/workflows"
CALLS = {
    "lint": "quality-lint",
    "clippy-x64": "quality-clippy",
    "tidy-x64": "quality-tidy",
    "test-x64": "test-native",
    "test-tsf-diagnostics": "test-tsf-diagnostics",
    "ipc-priority-benchmark": "test-ipc-benchmark",
    "build": "build-x64",
    "build-x64-experimental": "build-x64-experimental",
    "build-x86": "build-x86",
    "build-arm64": "build-arm64",
    "validate-delivery": "release-validate",
    "release": "release-upstream",
    "rabbit-release": "release-rabbit",
}


def job_body(workflow, job_id):
    jobs = workflow.split("\njobs:\n", 1)[1]
    return re.search(rf"(?m)^  {re.escape(job_id)}:\n(.*?)(?=^  [\w-]+:\n|\Z)",
                     jobs, re.S)[1]


def reusable_workflow(job_id):
    return (WORKFLOWS / (CALLS[job_id] + ".yml")).read_text(encoding="utf-8")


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
        lanes = [
            lane for job in CALLS
            for lane in re.findall(r"^\s+sdk-lane: (\S+)\s*$", reusable_workflow(job), re.MULTILINE)
        ]
        self.assertEqual(len(lanes), 9)
        self.assertEqual(len(lanes), len(set(lanes)), "Distinct workloads must not compete for one SDK cache")


    def test_reusable_workflows_preserve_individual_job_results(self):
        workflow = (WORKFLOWS / "ci.yml").read_text(encoding="utf-8")
        calls = re.findall(r"(?m)^    uses: \./\.github/workflows/([\w-]+)\.yml$", workflow)
        self.assertCountEqual(calls, CALLS.values())
        for job, filename in CALLS.items():
            with self.subTest(job=job):
                caller = job_body(workflow, job)
                leaf = reusable_workflow(job)
                trigger, body = leaf.split("\njobs:\n", 1)
                self.assertIn("\non:\n  workflow_call:\n", trigger)
                self.assertNotRegex(trigger, r"(?m)^  (push|pull_request|workflow_dispatch|schedule):")
                self.assertEqual(re.findall(r"(?m)^  ([\w-]+):$", body), ["run"])
                self.assertIn(f"uses: ./.github/workflows/{filename}.yml", caller)
                self.assertNotRegex(body, r"(?m)^    (if|needs):")
                if job == "ipc-priority-benchmark":
                    self.assertIn("    continue-on-error: true", body)
                    self.assertNotIn(job, GATE.REQUIRED)
                else:
                    self.assertNotRegex(body, r"(?m)^    continue-on-error:")
                if job == GATE.EXPERIMENTAL_JOB:
                    self.assertIn("if: needs.lint.outputs.experimental == 'true'", caller)
                elif job not in GATE.DELIVERY_JOBS:
                    self.assertNotRegex(caller, r"(?m)^    if:")
                self.assertNotIn("secrets: inherit", caller)
                self.assertNotIn("needs.lint.", body)
                for secret in set(re.findall(r"secrets\.(\w+)", body)):
                    self.assertIn(f"      {secret}:\n        required: false", trigger)
                    self.assertIn(f"{secret}: ${{{{ secrets.{secret} }}}}", caller)
                for param in set(re.findall(r"inputs\.(\w+)", body)):
                    self.assertIn(f"      {param}:\n        type: string\n        required: true", trigger)
                    if job != "lint":
                        self.assertIn(f"{param}: ${{{{ needs.lint.outputs.{param} }}}}", caller)
                if job in ("release", "rabbit-release"):
                    self.assertIn("permissions:\n      contents: write", caller)
                    self.assertIn("permissions:\n      contents: write", body)
                else:
                    self.assertNotIn("contents: write", caller + body)
        lint = reusable_workflow("lint")
        for output in ("librime_revision", "artifact_version", "experimental"):
            self.assertIn(f"value: ${{{{ jobs.run.outputs.{output} }}}}", lint)
        self.assertIn(
            "delivery: ${{ github.event_name == 'workflow_dispatch' && inputs.delivery || "
            "(github.ref_type == 'tag' && 'stable' || 'nightly') }}",
            job_body(workflow, "lint"))
        self.assertIn('WEASEL_LIBRIME_DELIVERY: ${{ inputs.delivery }}', lint)
        self.assertIn('librime_revision.resolve_delivery(os.getenv("WEASEL_LIBRIME_DELIVERY"))', lint)
        rabbit = reusable_workflow("rabbit-release")
        self.assertIn("group: rabbit-release-", rabbit)
        self.assertIn("cancel-in-progress: false", rabbit)

    def test_release_scripts_are_directly_called_and_syntax_checked(self):
        scripts = {
            "validate-delivery": "validate-appcasts.sh",
            "release": "publish-upstream.sh",
            "rabbit-release": "publish-rabbit.sh",
        }
        for job, filename in scripts.items():
            with self.subTest(job=job):
                path = ROOT / ".github/scripts/release" / filename
                self.assertTrue(path.is_file())
                self.assertNotIn(b"\r\n", path.read_bytes())
                self.assertIn(f"run: bash -e .github/scripts/release/{filename}",
                              reusable_workflow(job))
        self.assertIn("for script in .github/scripts/release/*.sh; do", reusable_workflow("lint"))
        self.assertIn('bash -n "$script"', reusable_workflow("lint"))

    def test_native_test_targets_match_source_directories(self):
        suites = {
            "test-common", "test-config-menu", "test-engine", "test-render",
            "test-response-parser", "test-rust-style", "test-system-theme",
            "test-tsf-lifecycle",
        }
        actual = set()
        for recipe in (ROOT / "test").glob("*/xmake.lua"):
            source = recipe.read_text(encoding="utf-8")
            if "add_tests(" not in source:
                continue
            target = recipe.parent.name
            self.assertIn(f'target("{target}")', source)
            self.assertRegex(source, r'add_tests\("native", \{group = "native"')
            actual.add(target)
        self.assertEqual(suites, actual)
        native = reusable_workflow("test-x64")
        diagnostics = reusable_workflow("test-tsf-diagnostics")
        benchmark = reusable_workflow("ipc-priority-benchmark")
        self.assertIn("test-response-parser/native", native)
        self.assertIn("test-tsf-lifecycle/native", diagnostics)
        self.assertIn("xmake build test-response-parser", benchmark)
        self.assertIn("xmake run test-response-parser", benchmark)
        manual = ROOT / "test/test-ipc-manual"
        self.assertIn('target("test-ipc-manual")', (manual / "xmake.lua").read_text())
        self.assertIn('L"test-ipc-manual.exe"', (manual / "ipc_console.cc").read_text(encoding="utf-8-sig"))

    def test_tidy_job_is_required_and_strict(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        caller = job_body(workflow, "tidy-x64")
        self.assertIn("uses: ./.github/workflows/quality-tidy.yml", caller)
        job = job_body(reusable_workflow("tidy-x64"), "run")
        self.assertIn("tidy-x64", GATE.REQUIRED)
        self.assertIn("xmake tidy --strict -j 4 -y", job)
        self.assertIn("if ($LASTEXITCODE) { exit $LASTEXITCODE }", job)
        self.assertNotRegex(job, r"(?m)^\s+(?:if|continue-on-error):")
        self.assertNotIn("--files", job)
        self.assertIn("cache-llvm-toolchain: 'true'", job)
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
        for component in ("weasel-sdk-v3-", "inputs.librime-delivery", "runner.os", "runner.arch", "inputs.sdk-lane",
                          "inputs.librime-revision", "steps.toolchain.outputs.fingerprint", "xmake/packages.lua"):
            self.assertIn(component, key)
        self.assertNotIn("'xmake.lua'", key)
        self.assertNotIn("plum", key)
        for recipe in ("librime-sdk.lua", "librime_revision.lua", "wil.lua", "winsparkle-sdk.lua"):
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
