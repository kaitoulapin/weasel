-- The release includes OpenCC runtime data in the SDK; the separate
-- rime-deps archive is only needed when consuming the static native SDK.
package("weasel-librime-sdk")
  set_description("The xbuild librime SDK for Weasel")
  set_homepage("https://github.com/kaitoulapin/librime")
  set_kind("library")

  local release = "https://github.com/kaitoulapin/librime/releases/download/$(version)/rime-$(version)-Windows-msvc-"
  if is_arch("x86") then
    add_urls(release .. "x86.7z")
    add_versions("1.19.0-xbuild.1", "3f7e77013d591327323e6e0c23b9da392a1fe5a04f6716d5be252cee9bb717b3")
  else
    add_urls(release .. "x64.7z")
    add_versions("1.19.0-xbuild.1", "724150c6876509064ca4ce0fbf1f06e23c7b3adbaffc0217b31f750ae0bfcdc3")
  end

  add_links("rime")

  on_install("windows|x86", "windows|x64", function (package)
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

if is_arch("x86", "x64") then
  add_requires("weasel-librime-sdk 1.19.0-xbuild.1", {system = false, configs = {shared = true}})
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
    local output = path.join(os.projectdir(), "output")
    local bindir = is_arch("x86") and path.join(output, "Win32") or output
    os.mkdir(bindir)
    os.cp(path.join(sdk:installdir(), "bin", "rime.dll"), bindir)
    os.mkdir(path.join(output, "data"))
    os.cp(path.join(sdk:installdir(), "share", "opencc"), path.join(output, "data"))
  end)
rule_end()

rule("weasel.boost-wide-serialization")
  on_load(function (target)
    local boost = target:pkg("boost")
    -- Xrepo builds wserialization with serialization, but does not export
    -- the former as a link name. Weasel IPC uses wide text archives.
    local libs = os.files(path.join(boost:installdir(), "lib", "*boost_wserialization*.lib"))
    assert(#libs == 1, "expected one Boost wide serialization library")
    target:add("links", path.basename(libs[1]))
  end)
rule_end()

package("weasel-winsparkle-sdk")
  set_description("Official WinSparkle SDK for Weasel")
  set_homepage("https://winsparkle.org/")
  set_license("MIT")
  set_kind("library")
  add_urls("https://github.com/vslavik/winsparkle/releases/download/v$(version)/WinSparkle-$(version).zip")
  add_versions("0.9.4", "6037df37fc263bd1650a1c4949681a9d40ffe991d01f35892a406cb5d103c976")
  add_links("WinSparkle")
  on_install("windows|x86", "windows|x64", function(package)
    local root = os.isdir("include") and "." or "WinSparkle-" .. package:version_str()
    local binaries = path.join(root, package:is_arch("x86") and "Win32" or "x64", "Release")
    os.cp(path.join(root, "include"), package:installdir())
    os.cp(path.join(binaries, "WinSparkle.lib"), package:installdir("lib"))
    os.cp(path.join(binaries, "WinSparkle.dll"), package:installdir("bin"))
    os.cp(path.join(root, "COPYING"), path.join(package:installdir("share"), "COPYING-WinSparkle.txt"))
    os.cp(path.join(root, "COPYING.expat"), path.join(package:installdir("share"), "COPYING-WinSparkle-expat.txt"))
  end)
package_end()

if is_arch("x86", "x64") then
  add_requires("weasel-winsparkle-sdk 0.9.4", {system = false, configs = {shared = true}})
end