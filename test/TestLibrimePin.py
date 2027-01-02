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
        run("git", "init", "--quiet", "--initial-branch=fixture", cwd=source)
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
        shutil.copyfile(root / "xmake/packages/librime_revision.lua", project / "librime_revision.lua")
        package_name = "pinprobe" + seed[:8]
        recipe = r'''
set_project("pin-regression")
package("__PACKAGE__")
  set_kind("library")
  add_urls("__SOURCE__")
  add_configs("source_revision", {description = "Full Git source revision", default = "", type = "string"})
  add_configs("messagepack_cache", {description = "Compiled cache mode", default = "n", type = "string"})
  on_source(function (package)
    import("librime_revision", {rootdir = os.projectdir()})
    librime_revision.pin(package)
  end)
  on_install(function (package)
    import("librime_revision", {rootdir = os.projectdir()})
    local revision = librime_revision.selected_revision(package)
    local actual = os.iorunv("git", {"rev-parse", "HEAD"}):trim()
    assert(actual == revision, "checkout did not match the complete Git SHA")
    io.writefile(path.join(package:installdir(), "revision.txt"), actual)
    print("PIN_VERIFIED " .. revision .. " " .. package:buildhash() .. " " .. package:config("messagepack_cache"))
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
        # Route real ls-remote calls to the local fixture without accessing
        # GitHub. Stable must keep its release commit even as HEAD advances.
        env.update({"GIT_CONFIG_COUNT": str(index + 2),
                    f"GIT_CONFIG_KEY_{index + 1}": f"url.{source.as_uri()}.insteadOf",
                    f"GIT_CONFIG_VALUE_{index + 1}": "https://github.com/kaitoulapin/librime.git"})
        env.pop("WEASEL_LIBRIME_REVISION", None)
        stable = "4b04c6e7071e978b95fd185f52256e3464ea051c"
        import_code = 'import("librime_revision", {rootdir = os.curdir()}); '
        for revision in revisions.values():
            run("git", "branch", "-f", "rabbit", revision, cwd=source)
            for delivery, expected in (("nightly", revision), ("stable", stable)):
                env["WEASEL_LIBRIME_DELIVERY"] = delivery
                code = import_code + 'print("DELIVERY_PIN " .. librime_revision.resolve() .. " " .. librime_revision.messagepack_cache())'
                output = run("xmake", "l", "-c", code, cwd=project, env=env)
                match = re.search(r"DELIVERY_PIN ([0-9a-f]{40}) ([yn])", output)
                assert match and match[1] == expected and match[2] == ("y" if delivery == "nightly" else "n"), (delivery, expected, output)

                # The same resolver call as the CI plan must ignore any
                # inherited explicit revision and select the requested channel.
                env["WEASEL_LIBRIME_REVISION"] = "0" * 40
                code = import_code + (
                    'local sha, label = librime_revision.resolve_delivery(os.getenv("WEASEL_LIBRIME_DELIVERY")); '
                    'print("DELIVERY_PIN " .. sha .. " " .. label)')
                output = run("xmake", "l", "-c", code, cwd=project, env=env)
                label = "1.19.2-xbuild.1" if delivery == "stable" else "rabbit HEAD"
                assert f"DELIVERY_PIN {expected} {label}" in output, output
                env.pop("WEASEL_LIBRIME_REVISION")
        env["WEASEL_LIBRIME_DELIVERY"] = "invalid"
        try:
            run("xmake", "l", "-c", import_code + 'librime_revision.resolve()', cwd=project, env=env)
        except RuntimeError as error:
            assert "librime delivery must be stable or nightly" in str(error), error
        else:
            raise AssertionError("invalid channel silently selected a revision")
        env.pop("WEASEL_LIBRIME_DELIVERY", None)

        env["WEASEL_LIBRIME_REVISION"] = revisions["alpha"]
        output = run("xmake", "l", "-c", import_code + 'print("MODE " .. librime_revision.messagepack_cache())', cwd=project, env=env)
        assert "MODE n" in output, output
        env["WEASEL_LIBRIME_DELIVERY"] = "nightly"
        hashes = set()
        for kind, revision in sorted(revisions.items()):
            env["WEASEL_LIBRIME_REVISION"] = revision
            output = run("xmake", "f", "-m", "release", "-y", "-c", cwd=project, env=env)
            print(output, end="")
            match = re.search(r"PIN_VERIFIED ([0-9a-f]{40}) ([0-9a-f]+) ([yn])", output)
            assert match and match[1] == revision and match[3] == "y", f"{kind} revision was not verified"
            hashes.add(match[2])
        assert len(hashes) == 2, "distinct revisions share an installation cache hash"
        # Same source revision, different delivery: it must install to a new SDK
        # cache identity, not reuse the Nightly binary with MessagePack enabled.
        env["WEASEL_LIBRIME_DELIVERY"] = "stable"
        output = run("xmake", "f", "-m", "release", "-y", "-c", cwd=project, env=env)
        match = re.search(r"PIN_VERIFIED ([0-9a-f]{40}) ([0-9a-f]+) ([yn])", output)
        assert match and match[1] == revision and match[3] == "n", output
        assert match[2] not in hashes, "different delivery modes share an SDK cache"
        print("Stable and Nightly delivery pins, exact Git revisions, and cache identities verified.")


if __name__ == "__main__":
    main()
