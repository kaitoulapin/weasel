"""Exercise Xmake's actual Git package resolver without building librime."""

import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import uuid


def run(*args, cwd=None, env=None):
    result = subprocess.run(args, cwd=cwd, env=env, text=True,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if result.returncode:
        raise RuntimeError(f"{args[0]} failed ({result.returncode}):\n{result.stdout}")
    return result.stdout


def main():
    root = Path(__file__).resolve().parents[1]
    with tempfile.TemporaryDirectory(prefix="wp-pin-") as temporary:
        base = Path(temporary)
        source = base / "source.git"
        source.mkdir()
        run("git", "init", "--quiet", cwd=source)
        # Obtain real commits of both classifications. The seed also prevents
        # a prior run's installed package from satisfying this run's checks.
        seed = uuid.uuid4().hex
        revisions = {}
        for index in range(128):
            run("git", "-c", "user.name=Weasel fixture", "-c",
                "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false",
                "commit", "--quiet", "--allow-empty", "-m", f"{seed}-{index}", cwd=source)
            sha = run("git", "rev-parse", "HEAD", cwd=source).strip()
            revisions.setdefault("numeric" if sha[0].isdigit() else "alpha", sha)
            if len(revisions) == 2:
                break
        assert set(revisions) == {"alpha", "numeric"}

        project = base / "project"
        project.mkdir()
        shutil.copyfile(root / "xmake/packages/librime_head.lua", project / "librime_head.lua")
        package_name = "pinprobe" + seed[:8]
        recipe = r'''
set_project("pin-regression")
package("__PACKAGE__")
  set_kind("library")
  add_urls("__SOURCE__")
  add_configs("source_revision", {description = "Full Git source revision", default = "", type = "string"})
  on_source(function (package)
    import("librime_head", {rootdir = os.projectdir()})
    librime_head.pin(package)
  end)
  on_install(function (package)
    import("librime_head", {rootdir = os.projectdir()})
    local revision = librime_head.selected_revision(package)
    local actual = os.iorunv("git", {"rev-parse", "HEAD"}):trim()
    assert(actual == revision, "checkout did not match the complete Git SHA")
    io.writefile(path.join(package:installdir(), "revision.txt"), actual)
    print("PIN_VERIFIED " .. revision .. " " .. package:buildhash())
  end)
package_end()
add_requires("__PACKAGE__ rabbit", {system = false})
target("pin-regression")
  set_kind("phony")
  add_packages("__PACKAGE__")
'''
        (project / "xmake.lua").write_text(recipe.replace("__PACKAGE__", package_name)
                                           .replace("__SOURCE__", source.as_uri()), encoding="utf-8")
        env = os.environ.copy()
        env.pop("XMAKE_PROJECT_DIR", None)
        env.pop("XMAKE_CONFIGDIR", None)
        index = int(env.get("GIT_CONFIG_COUNT", "0"))
        env.update({"GIT_CONFIG_COUNT": str(index + 1),
                    f"GIT_CONFIG_KEY_{index}": "core.longpaths",
                    f"GIT_CONFIG_VALUE_{index}": "true"})
        hashes = set()
        for kind, revision in sorted(revisions.items()):
            env["WEASEL_LIBRIME_REVISION"] = revision
            output = run("xmake", "f", "-m", "release", "-y", "-c", cwd=project, env=env)
            print(output, end="")
            match = re.search(r"PIN_VERIFIED ([0-9a-f]{40}) ([0-9a-f]+)", output)
            assert match and match[1] == revision, f"{kind} revision was not verified"
            hashes.add(match[2])
        assert len(hashes) == 2, "distinct revisions share an installation cache hash"
        print("Both exact Git revision classifications and cache identities verified.")


if __name__ == "__main__":
    main()
