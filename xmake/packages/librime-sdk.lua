-- The C++ and Rust targets consume the same SDK, built from one immutable
-- source snapshot: a published release for stable, Rabbit HEAD for Nightly.
package("weasel-librime-sdk")
  set_description("The Rabbit librime SDK for Weasel")
  set_homepage("https://github.com/kaitoulapin/librime")
  set_kind("library")
  add_urls("https://github.com/kaitoulapin/librime.git")
  add_links("rime")
  add_configs("source_revision", {description = "Full Git source revision", default = "", type = "string"})
  add_configs("messagepack_cache", {description = "Compiled configuration cache", default = "n", type = "string"})

  -- Xmake invokes on_source before selecting the package version and cache key.
  on_source(function (package)
    import("librime_revision", {rootdir = path.join(os.projectdir(), "xmake", "packages")})
    librime_revision.pin(package)
  end)

  on_install("windows|x86", "windows|x64", "windows|arm64", function (package)
    import("librime_revision", {rootdir = path.join(os.projectdir(), "xmake", "packages")})
    local revision = librime_revision.selected_revision(package)
    local actual = os.iorunv("git", {"rev-parse", "HEAD"}):trim()
    -- Xmake's *source* cache may still share the short display SHA. If a
    -- cached checkout belongs to another commit, fetch the exact requested
    -- object rather than reusing it or silently building an incorrect SDK.
    if actual ~= revision then
      os.vrunv("git", {"-c", "core.longpaths=true", "fetch", "--depth=1", "--no-tags",
        "https://github.com/kaitoulapin/librime.git", revision})
      os.vrunv("git", {"-c", "core.longpaths=true", "checkout", "--quiet", "--detach", "FETCH_HEAD"})
      actual = os.iorunv("git", {"rev-parse", "HEAD"}):trim()
    end
    assert(actual == revision, "unexpected librime source revision: " .. actual)
    import("package.tools.xmake")
    -- Xmake's package cache adds several path components before librime's
    -- managed plugin checkouts. Scope Git long-path support to this build.
    local envs = xmake.buildenvs(package)
    local index = tonumber(os.getenv("GIT_CONFIG_COUNT")) or 0
    envs.GIT_CONFIG_COUNT = tostring(index + 1)
    envs["GIT_CONFIG_KEY_" .. index] = "core.longpaths"
    envs["GIT_CONFIG_VALUE_" .. index] = "true"
    -- MSVC also uses relative paths from its working directory. A shorter
    -- object directory alone is insufficient when the source is deeply nested.
    -- Fetch the already verified cache checkout locally into a short,
    -- architecture-specific build tree, without another network download.
    local source = path.join(os.projectdir(), "build", "rime-sdk", revision, package:arch(), "src")
    if not os.isdir(path.join(source, ".git")) then
      os.mkdir(source)
      os.vrunv("git", {"-C", source, "init", "--quiet"})
    end
    local head = try {function() return os.iorunv("git", {"-C", source, "rev-parse", "HEAD"}):trim() end}
    if head ~= revision then
      os.vrunv("git", {"-C", source, "-c", "core.longpaths=true", "fetch", "--depth=1", "--no-tags", os.curdir(), revision})
      os.vrunv("git", {"-C", source, "-c", "core.longpaths=true", "checkout", "--quiet", "--detach", "FETCH_HEAD"})
    end
    assert(os.iorunv("git", {"-C", source, "rev-parse", "HEAD"}):trim() == revision,
           "unexpected project-local librime revision")
    assert(os.iorunv("git", {"-C", source, "status", "--porcelain", "--untracked-files=no"}):trim() == "",
           "project-local librime source has tracked modifications")
    -- Force the child project root as well: the short checkout is nested in
    -- Weasel, so relying on Xmake's parent-project discovery is ambiguous.
    envs.XMAKE_PROJECT_DIR = source
    envs.XMAKE_CONFIGDIR = source
    local function run(args)
      os.vrunv(os.programfile(), args, {envs = envs, curdir = source})
    end
    local cache = package:config("messagepack_cache")
    assert(cache == "y" or cache == "n", "invalid librime cache mode")
    local options = io.readfile(path.join(source, "xmake", "options.lua"))
    local supports_cache = options and options:find('option("messagepack_cache")', 1, true)
    assert(cache == "n" or supports_cache, "Nightly requires the MessagePack cache option")
    local args = {"f", "-P", source, "-p", package:plat(), "-a", package:arch(),
      "-m", "release", "--toolchain=msvc", "--runtimes=MT", "--builddir=build",
      "--library=shared", "--deps=managed", "--tests=n", "--tools=n",
      "--merged_plugins=y", "-y", "-c"}
    if supports_cache then
      table.insert(args, "--messagepack_cache=" .. cache)
    end
    run(args)
    run({"build", "-P", source, "-y"})
    run({"install", "-P", source, "--packages=n", "-o", package:installdir(), "-y"})
    local sdk = package:installdir()
    assert(os.isfile(path.join(sdk, "include", "rime_api.h")) and
           os.isfile(path.join(sdk, "include", "rime_levers_api.h")) and
           os.isfile(path.join(sdk, "lib", "rime.lib")) and
           os.isfile(path.join(sdk, "bin", "rime.dll")) and
           os.isfile(path.join(sdk, "share", "rime-data", "opencc", "s2t.json")),
           "incomplete Rabbit librime SDK")
    io.writefile(path.join(sdk, "rabbit-revision.txt"), revision .. "\n")
    io.writefile(path.join(sdk, "rabbit-messagepack-cache.txt"), cache .. "\n")
  end)
package_end()

if is_arch("x86", "x64", "arm64") then
  add_requires("weasel-librime-sdk rabbit", {system = false, configs = {shared = true, runtimes = "MT"}})
end

rule("weasel.rime-sdk")
  on_load(function (target)
    local sdk = target:pkg("weasel-librime-sdk")
    -- The targets suppress the package's default include flags so Xmake
    -- does not append a duplicate SDK path after legacy staged headers.
    target:set("includedirs", table.join({path.join(sdk:installdir(), "include")}, table.wrap(target:get("includedirs"))))
  end)
rule_end()

rule("weasel.stage-rime-runtime")
  after_build(function (target)
    local sdk = target:pkg("weasel-librime-sdk")
    import("windows_arch", {rootdir = path.join(os.projectdir(), "xmake", "windows")})
    local bindir = windows_arch.output_dir(os.projectdir(), target:arch())
    os.mkdir(bindir)
    os.cp(path.join(sdk:installdir(), "bin", "rime.dll"), bindir)
    os.mkdir(path.join(bindir, "data"))
    os.cp(path.join(sdk:installdir(), "share", "rime-data", "opencc"), path.join(bindir, "data"))
  end)
rule_end()
