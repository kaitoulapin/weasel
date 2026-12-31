-- Clang cannot consume MSVC IFCs. Use Xmake's own Clang toolchain and
-- checker in an isolated configuration, without touching the release build.
task("tidy")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    local root = os.projectdir()
    local target = option.get("target") or "weasel-tsf"
    -- Analyze native targets; the main TSF target is compiled as an isolated archive.
    local supported = {
      ["weasel-tsf"] = "weasel-tsf", ["weasel-tsf-input"] = "weasel-tsf/input",
      ["weasel-tsf-common"] = "weasel-tsf/common", ["weasel-tsf-state"] = "weasel-tsf", ["weasel-engine-fixture"] = "test/test-common/engine-fixture",
      ["weasel-tsf-ipc"] = "weasel-tsf/ipc", ["weasel-ipc-fixture"] = "test/test-common/ipc/legacy-server", ["weasel-tsf-ui"] = "weasel-tsf/ui",
    }
    assert(supported[target], "choose a native target (see xmake tidy --help)")
    local llvm = import("llvm", {rootdir = path.join(root, "xmake", "lint")})
    local bindir = llvm.bindir()
    print("Using Xmake-managed LLVM " .. llvm.version())
    local analysis = path.join(root, "build", "clang-tidy", llvm.version())
    local artifacts = path.join(analysis, "artifacts")
    local databases = path.join(analysis, "database-targets")
    os.mkdir(analysis)
    local strict_config
    if option.get("strict") then
      -- Xmake's checker accepts a config file, not --warnings-as-errors.
      -- Preserve the project checks and options; promote diagnostics only.
      local config, replacements = io.readfile(path.join(root, ".clang-tidy")):gsub(
          "\nWarningsAsErrors:[^\r\n]*", "\nWarningsAsErrors: '*'")
      assert(replacements == 1, "Expected one WarningsAsErrors setting in .clang-tidy")
      strict_config = path.join(analysis, "strict.clang-tidy")
      io.writefile(strict_config, config)
    end
    local envs = {
      XMAKE_CONFIGDIR = path.join(analysis, "config"),
      PATH = bindir .. path.envsep() .. (os.getenv("PATH") or "")
    }
    local function run(args)
      os.execv(os.programfile(), args, {curdir = root, envs = envs})
    end
    -- Configure and compile Clang PCMs, needed even by syntax-only analysis.
    -- Do not reuse module artifacts from unbuilt targets: Xmake's compilation
    -- database generator prepares the entire project, even with -t.
    local fixture = target == "weasel-engine-fixture" or target == "weasel-ipc-fixture"
    run({"f", "-p", "windows", "-a", "x64", "-m", "release",
         "--toolchain=clang-cl", fixture and "--tests=y" or "--tests=n",
         "--tsf-analysis=y", "--tsf-diagnostics=y",
         "--policies=build.c++.modules.reuse:n", "-o", artifacts, "-y"})
    run({"build", target})
    local targets = target == "weasel-tsf" and
        {"weasel-tsf-common", "weasel-tsf-state", "weasel-tsf-input", "weasel-tsf-ipc",
         "weasel-tsf-ui", "weasel-tsf"} or {target}
    local jobs = option.get("jobs")
    -- The target's compilation database includes generated CXX translation
    -- units, dependency modules and std. They must compile, but they are
    -- not this target's own sources. Preserve its analysis scope while keeping
    -- the complete database for module resolution.
    import("core.base.json")
    local function normalized(file, directory)
      return path.absolute(file, directory):gsub("\\", "/")
    end
    local root_prefix = normalized(root):lower() .. "/"
    local requested = option.get("files")
    local selected = {}
    if requested then
      for _, pattern in ipairs(path.splitenv(requested)) do
        for _, file in ipairs(os.files(pattern)) do
          selected[normalized(file, root):lower()] = true
        end
      end
    end
    local seen, total = {}, 0
    -- Each target has its own compilation database and module artifacts.
    -- Do not analyze dependency module imports twice in the aggregate scan.
    for _, native in ipairs(targets) do
      local database = path.join(databases, native)
      run({"project", "-k", "compile_commands", "-t", native, "--lsp=clangd", database})
      local source_prefix = supported[native]:lower() .. "/"
      local files = {}
      for _, entry in ipairs(json.loadfile(path.join(database, "compile_commands.json"))) do
        local file = normalized(entry.file, entry.directory)
        local key = file:lower()
        local relative = key:sub(#root_prefix + 1)
        if key:startswith(root_prefix) and
           relative:startswith(source_prefix) and
           (relative:endswith(".cc") or relative:endswith(".ccm") or relative:endswith(".cpp")) and
           (not requested or selected[key]) and not seen[key] then
          seen[key] = true
          table.insert(files, file:sub(#root_prefix + 1))
        end
      end
      table.sort(files)
      if #files > 0 then
        local args = {"check", "clang.tidy", "--compdb=" .. database}
        if strict_config then table.insert(args, "--configfile=" .. strict_config) end
        if not option.get("statistics") then table.insert(args, "--quiet") end
        if jobs then table.insert(args, "--jobs=" .. jobs) end
        table.insert(args, "--files=" .. path.joinenv(files))
        print("Analyzing " .. native .. " (" .. #files .. " source files)")
        run(args)
        total = total + #files
      end
    end
    if total == 0 then
      assert(not strict_config, "Strict Clang-Tidy requires at least one source file")
      print("No project source files match the analysis selection.")
    else
      print("Total unique native source files analyzed: " .. total)
      if target == "weasel-tsf" and not requested then
        local expected = {}
        for _, suffix in ipairs({".cc", ".ccm", ".cpp"}) do
          for _, file in ipairs(os.files(path.join(root, "weasel-tsf", "**" .. suffix))) do
            local key = normalized(file, root):lower()
            if not seen[key] then table.insert(expected, file) end
          end
        end
        assert(#expected == 0, "Missing TSF analysis units: " .. table.concat(expected, ", "))
      end
    end
  end)
  set_menu {
    usage = "xmake tidy [options] [target]",
    description = "Analyze native C++ with Core Guidelines using an isolated LLVM build.",
    options = {
      {nil, "target", "v", "weasel-tsf", "Native target to analyze (default: entire TSF).",
        values = {"weasel-tsf", "weasel-tsf-common", "weasel-tsf-state", "weasel-tsf-input", "weasel-engine-fixture", "weasel-tsf-ipc", "weasel-ipc-fixture", "weasel-tsf-ui"}},
      {"f", "files", "kv", nil, "Restrict analysis to source file patterns in the target."},
      {"j", "jobs", "kv", nil, "Number of parallel Clang-Tidy jobs."},
      {nil, "strict", "k", nil, "Treat Clang-Tidy warnings as errors and require a nonempty analysis."},
      {nil, "statistics", "k", nil, "Show suppressed-warning statistics."}
    }
  }
task_end()
