-- Clang cannot consume MSVC IFCs. Use Xmake's own Clang toolchain and
-- checker in an isolated configuration, without touching the release build.
task("tidy")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    local root = os.projectdir()
    local target = option.get("target") or "weasel-common"
    -- These targets build native archives, not deployable executables.
    local supported = {
      ["weasel-common"] = "weasel-common", ["weasel-engine-native"] = "weasel-rs-native/engine",
      WeaselIPC = "WeaselIPC", WeaselIPCServer = "WeaselIPCServer", WeaselUI = "WeaselUI",
      ["weasel-server-native"] = "weasel-rs-native/server",
      ["weasel-config-native"] = "weasel-rs-native/config", ["weasel-config-ui-native"] = "weasel-rs-native/config-ui"
    }
    assert(supported[target], "choose a native target (see xmake tidy --help)")
    local llvm = import("llvm", {rootdir = path.join(root, "xmake", "lint")})
    local bindir = llvm.bindir()
    print("Using Xmake-managed LLVM " .. llvm.version())
    local analysis = path.join(root, "build", "clang-tidy", llvm.version())
    local artifacts = path.join(analysis, "artifacts")
    local database = path.join(analysis, "database")
    os.mkdir(analysis)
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
    run({"f", "-p", "windows", "-a", "x64", "-m", "release",
         "--toolchain=clang-cl", "--tests=n",
         "--policies=build.c++.modules.reuse:n", "-o", artifacts, "-y"})
    run({"build", target})
    run({"project", "-k", "compile_commands", "-t", target, "--lsp=clangd", database})
    local args = {"check", "clang.tidy", "--compdb=" .. database}
    if not option.get("statistics") then table.insert(args, "--quiet") end
    local jobs = option.get("jobs")
    if jobs then table.insert(args, "--jobs=" .. jobs) end
    -- The target's compilation database includes generated CXX translation
    -- units, dependency modules and std. They must compile, but they are
    -- not this target's own sources. Preserve its analysis scope while keeping
    -- the complete database for module resolution.
    import("core.base.json")
    local function normalized(file, directory)
      return path.absolute(file, directory):gsub("\\", "/")
    end
    local root_prefix = normalized(root):lower() .. "/"
    local source_prefix = supported[target]:lower() .. "/"
    local requested = option.get("files")
    local selected = {}
    if requested then
      for _, pattern in ipairs(path.splitenv(requested)) do
        for _, file in ipairs(os.files(pattern)) do
          selected[normalized(file, root):lower()] = true
        end
      end
    end
    local files, seen = {}, {}
    for _, entry in ipairs(json.loadfile(path.join(database, "compile_commands.json"))) do
      local file = normalized(entry.file, entry.directory)
      local key = file:lower()
      local relative = key:sub(#root_prefix + 1)
      if key:startswith(root_prefix) and
         relative:startswith(source_prefix) and
         (not requested or selected[key]) and not seen[key] then
        seen[key] = true
        table.insert(files, file:sub(#root_prefix + 1))
      end
    end
    table.sort(files)
    if #files == 0 then
      print("No project source files match the analysis selection.")
      return
    end
    table.insert(args, "--files=" .. path.joinenv(files))
    run(args)
  end)
  set_menu {
    usage = "xmake tidy [options] [target]",
    description = "Analyze native C++ with Core Guidelines using an isolated LLVM build.",
    options = {
      {nil, "target", "v", "weasel-common", "Native static target to analyze.",
        values = {"weasel-common", "weasel-engine-native", "WeaselIPC", "WeaselIPCServer", "WeaselUI", "weasel-config-native", "weasel-config-ui-native", "weasel-server-native"}},
      {"f", "files", "kv", nil, "Restrict analysis to source file patterns in the target."},
      {"j", "jobs", "kv", nil, "Number of parallel Clang-Tidy jobs."},
      {nil, "statistics", "k", nil, "Show suppressed-warning statistics."}
    }
  }
task_end()
