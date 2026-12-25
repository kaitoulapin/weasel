-- One generation rule covers each Rust/C++ boundary.
rule("weasel.cxx")
  on_load(function(target)
    import("cxx-gen", {alias = "generator", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    local output, cpp = generator.generate_for(target)
    for _, dir in ipairs(output) do target:add("includedirs", dir, {public = true}) end
    for _, file in ipairs(cpp) do target:add("files", file) end
  end)
  before_build(function(target)
    import("cxx-gen", {alias = "generator", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    generator.generate_for(target)
  end)
rule_end()

-- Native implementation archives share the generated declarations with the
-- final Rust executable, which compiles the bridge translation unit once.
rule("weasel.cxx-header")
  on_load(function(target)
    import("cxx-gen", {alias = "generator", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    local output = generator.generate_for(target, "weasel.cxx-header")
    for _, dir in ipairs(output) do target:add("includedirs", dir, {public = true}) end
  end)
  before_build(function(target)
    import("cxx-gen", {alias = "generator", rootdir = path.join(os.projectdir(), "xmake", "rust")})
    generator.generate_for(target, "weasel.cxx-header")
  end)
rule_end()
