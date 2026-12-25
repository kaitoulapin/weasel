target("WeaselUI")
  add_deps("weasel-common")
  set_kind("static")
  set_policy("build.optimization.lto", is_mode("release"))
  add_links("user32", "Shlwapi", "dwmapi","shcore", "gdi32", "Shell32", "d2d1", "dwrite", 'dxgi', 'd3d11', 'dcomp')
  add_links('windowscodecs', 'ole32', 'icu')
  add_files("./*.cpp")
  add_defines('INITGUID')

