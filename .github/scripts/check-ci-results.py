"""Reject missing, failed or unexpectedly skipped required CI jobs."""

import json
import os
import sys

REQUIRED = frozenset({
    "lint", "clippy-x64", "tidy-x64", "test-x64", "test-tsf-diagnostics",
    "build", "build-x86", "build-arm64", "build-x64-experimental",
})
EXPERIMENTAL_JOB = "build-x64-experimental"


def verify(results, experimental):
    if set(results) != REQUIRED:
        raise ValueError(f"Missing or unexpected CI jobs: {sorted(set(results) ^ REQUIRED)}")
    for job in sorted(REQUIRED):
        expected = "skipped" if job == EXPERIMENTAL_JOB and not experimental else "success"
        actual = results[job].get("result")
        if actual != expected:
            raise ValueError(f"{job}: {actual} (expected {expected})")


DELIVERY_JOBS = frozenset({"required-checks", "validate-delivery", "release", "rabbit-release"})


def verify_delivery(results, event, repository, ref):
    if set(results) != DELIVERY_JOBS:
        raise ValueError(f"Missing or unexpected delivery jobs: {sorted(set(results) ^ DELIVERY_JOBS)}")
    is_tag = ref.startswith("refs/tags/")
    rabbit_push = event == "push" and (
        ref == "refs/heads/rabbit-ime" or (is_tag and "-rabbit." in ref)
    )
    expected = {
        "required-checks": "success",
        "validate-delivery": "success" if repository == "kaitoulapin/weasel" and (
            rabbit_push or event == "workflow_dispatch"
        ) else "skipped",
        "release": "success" if repository == "rime/weasel" and event == "push" and (
            is_tag or ref == "refs/heads/master"
        ) else "skipped",
        "rabbit-release": "success" if repository == "kaitoulapin/weasel" and rabbit_push else "skipped",
    }
    for job, value in expected.items():
        actual = results[job].get("result")
        if actual != value:
            raise ValueError(f"{job}: {actual} (expected {value})")


def main():
    if sys.argv[1:] == ["--delivery"]:
        results = json.loads(os.environ["RESULTS"])
        for job, data in sorted(results.items()):
            print(f"{job}: {data.get('result')}")
        verify_delivery(results, os.environ["EVENT"], os.environ["REPOSITORY"], os.environ["REF"])
        return
    experimental = os.environ["EXPERIMENTAL"]
    if experimental not in {"true", "false"}:
        raise ValueError("Missing or invalid experimental build plan")
    results = json.loads(os.environ["RESULTS"])
    for job, data in sorted(results.items()):
        print(f"{job}: {data.get('result')}")
    verify(results, experimental == "true")


if __name__ == "__main__":
    main()
