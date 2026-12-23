task("lint")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    import("lib.detect.find_tool")
    local root = os.projectdir()
    local format = option.get("clang-format")
    if not format then
      local tool = find_tool("clang-format-18") or find_tool("clang-format")
      format = assert(tool, "install clang-format 18 or pass --clang-format=PATH").program
    end
    local excludes = {}
    for _, name in ipairs(io.readfile(path.join(root, ".exclude_pattern.txt")):split("\n")) do
      excludes[name:trim():lower()] = true
    end
    local files = os.iorunv("git", {"-C", root, "ls-files", "--", "*.cpp", "*.cc", "*.ccm", "*.h"})
    local function flags() return option.get("fix") and {"-i"} or {"--dry-run", "--Werror"} end
    local args = flags()
    local first = #args
    for _, file in ipairs(files:split("\n")) do
      file = file:trim()
      local name = path.filename(file):lower()
      if not file:startswith("include/wtl/") and not excludes[name] and not excludes[path.basename(name)] then
        table.insert(args, path.join(root, file))
        if #args - first == 32 then
          os.vrunv(format, args)
          args = flags()
        end
      end
    end
    if #args > first then os.vrunv(format, args) end

    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    os.vrunv(cargo.program, table.join({"fmt", "--manifest-path", path.join(root, "rust", "Cargo.toml"), "--all"},
      option.get("fix") and {} or {"--check"}))
  end)
  set_menu {
    usage = "xmake lint [options]",
    description = "Check C++ and Rust formatting.",
    options = {
      {nil, "fix", "k", nil, "Apply formatting instead of checking."},
      {nil, "clang-format", "kv", nil, "Path to clang-format 18."}
    }
  }
task_end()