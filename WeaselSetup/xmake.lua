-- Native TSF registration is private to the CLI, not a separate executable.
target("WeaselSetup")
  set_kind("static")
  set_default(false)
  add_files("imesetup.cpp")
  -- Rust's linker consumes ordinary COFF objects, not MSVC LTCG objects.
  set_policy("build.optimization.lto", false)
target_end()
