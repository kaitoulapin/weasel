-- Use the same source set and LLVM package for format and lint.
task("lint")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    import("lib.detect.find_tool")
    local root = os.projectdir()
    local llvm = import("llvm", {rootdir = path.join(root, "xmake", "lint")})
    local format = llvm.program("clang-format")
    print("Using Xmake-managed LLVM " .. llvm.version())
    local excludes = {}
    for _, name in ipairs(io.readfile(path.join(root, ".exclude_pattern.txt")):split("\n")) do
      excludes[name:trim():lower()] = true
    end
    local files = os.iorunv("git", {"-C", root, "ls-files", "--", "*.cpp", "*.cc", "*.ccm", "*.h", "*.hpp"})
    local function flags() return option.get("fix") and {"-i"} or {"--dry-run", "--Werror"} end
    local args = flags()
    local first = #args
    local count = 0
    for _, file in ipairs(files:split("\n")) do
      file = file:trim()
      local name = path.filename(file):lower()
      if not excludes[name] and not excludes[path.basename(name)] then
        table.insert(args, path.join(root, file))
        count = count + 1
        if #args - first == 32 then
          os.vrunv(format, args)
          args = flags()
        end
      end
    end
    if #args > first then os.vrunv(format, args) end
    print("clang-format " .. (option.get("fix") and "formatted " or "checked ") .. count .. " files")

    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    import("core.base.json")
    local manifest = path.join(root, "weasel-rs", "Cargo.toml")
    local metadata = json.decode(os.iorunv(cargo.program, {"metadata", "--no-deps", "--locked",
      "--format-version", "1", "--manifest-path", manifest}))
    for _, package in ipairs(metadata.packages) do
      for _, dependency in ipairs(package.dependencies) do
        assert(not dependency.name:match("^librime%-sys") and not dependency.name:match("^rime%-sys"),
          package.name .. " must use the safe rime-api crate instead of " .. dependency.name)
      end
    end
    print("Rust workspace: no direct librime sys dependencies")
    os.vrunv(cargo.program, table.join({"fmt", "--manifest-path", path.join(root, "weasel-rs", "Cargo.toml"), "--all"},
      option.get("fix") and {} or {"--check"}))
  end)
  set_menu {
    usage = "xmake lint [options]",
    description = "Check C++ and Rust formatting with managed LLVM and rustfmt.",
    options = {
      {nil, "fix", "k", nil, "Apply formatting instead of checking."}
    }
  }
task_end()

task("format")
  set_category("plugin")
  on_run(function()
    import("core.base.task")
    import("core.base.option")
    task.run("lint", {fix = not option.get("dry-run")})
  end)
  set_menu {
    usage = "xmake format [options]",
    description = "Format tracked C++ and Rust sources with managed LLVM and rustfmt.",
    options = {
      {"n", "dry-run", "k", nil, "Check formatting without changing files."}
    }
  }
task_end()
