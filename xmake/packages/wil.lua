-- WIL is header-only. Pin the official release rather than the older Xrepo
-- recipe so all native Windows architectures use the same revision.
package("weasel-wil")
  set_kind("library", {headeronly = true})
  set_homepage("https://github.com/microsoft/wil")
  set_license("MIT")
  add_urls("https://github.com/microsoft/wil/archive/refs/tags/v$(version).tar.gz")
  add_versions("1.0.260126.7", "de9e03b38ff0ff8d22048f00b111cb631d21c550328f12530ccba71c05c9e361")
  on_install("windows", function(package)
    os.cp("include", package:installdir())
    os.cp("LICENSE", path.join(package:installdir("share"), "COPYING-WIL.txt"))
  end)
package_end()

add_requires("weasel-wil 1.0.260126.7", {system = false})
