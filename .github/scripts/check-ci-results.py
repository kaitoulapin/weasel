"""Reject missing, failed or unexpectedly skipped required CI jobs."""

import json
import os

REQUIRED = frozenset({
    "lint", "clippy-x64", "test-x64", "test-tsf-diagnostics",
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


def main():
    experimental = os.environ["EXPERIMENTAL"]
    if experimental not in {"true", "false"}:
        raise ValueError("Missing or invalid experimental build plan")
    results = json.loads(os.environ["RESULTS"])
    for job, data in sorted(results.items()):
        print(f"{job}: {data.get('result')}")
    verify(results, experimental == "true")


if __name__ == "__main__":
    main()
