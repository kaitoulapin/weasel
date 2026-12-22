-- The release includes OpenCC runtime data in the SDK; the separate
-- rime-deps archive is only needed when consuming the static native SDK.
package("weasel-librime-sdk")
  set_description("The xbuild librime SDK for Weasel")
  set_homepage("https://github.com/kaitoulapin/librime")
  set_kind("library")

  local release = "https://github.com/kaitoulapin/librime/releases/download/$(version)/rime-$(version)-Windows-msvc-"
  if is_arch("x86") then
    add_urls(release .. "x86.7z")
    add_versions("1.19.0-xbuild.2", "71e1e35202aa191e31cf96a37bff95e82a1d7f3062677f71ab27bae011d7fdb7")
  elseif is_arch("arm64") then
    add_urls(release .. "arm64.7z")
    add_versions("1.19.0-xbuild.2", "f5b1dddf844ebe4376c96ff5d8c8e29e306fb9cf2b1f661bcca5a62bcfa17fe5")
  else
    add_urls(release .. "x64.7z")
    add_versions("1.19.0-xbuild.2", "093e01b0e64b74612832fd232af2264bc0732258717500253b1e77a8d6fd9093")
  end

  add_links("rime")

  on_install("windows|x86", "windows|x64", "windows|arm64", function (package)
    local dist = os.isdir("dist") and "dist" or "."
    local headers = path.join(dist, "include")
    local importlib = path.join(dist, "lib", "rime.lib")
    local dll = path.join(dist, "bin", "rime.dll")
    local dictionaries = path.join(dist, "share", "rime-data", "opencc")
    assert(os.isfile(path.join(headers, "rime_api.h")) and
           os.isfile(path.join(headers, "rime_levers_api.h")) and
           os.isfile(importlib) and os.isfile(dll) and
           os.isfile(path.join(dictionaries, "s2t.json")),
           "incomplete librime SDK release")
    os.cp(headers, package:installdir())
    os.cp(importlib, package:installdir("lib"))
    os.cp(dll, package:installdir("bin"))
    os.cp(dictionaries, package:installdir("share"))
  end)
package_end()

if is_arch("x86", "x64", "arm64") then
  add_requires("weasel-librime-sdk 1.19.0-xbuild.2", {system = false, configs = {shared = true}})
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
    os.cp(path.join(sdk:installdir(), "share", "opencc"), path.join(bindir, "data"))
  end)
rule_end()
