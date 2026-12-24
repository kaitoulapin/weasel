-- Clang cannot consume MSVC IFCs. Use Xmake's own Clang toolchain and
-- checker in an isolated configuration, without touching the release build.
task("tidy")
  set_category("plugin")
  on_run(function()
    import("core.base.option")
    local root = os.projectdir()
    local target = option.get("target") or "weasel_common"
    -- These targets build native archives, not deployable executables.
    local supported = {
      weasel_common = true, ["weasel-engine-native"] = true, WeaselIPC = true,
      WeaselIPCServer = true, WeaselUI = true,
      ["weasel-config-native"] = true, ["weasel-config-ui-native"] = true
    }
    assert(supported[target], "choose a native static target (see xmake tidy --help)")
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
    run({"f", "-p", "windows", "-a", "x64", "-m", "release",
         "--toolchain=clang-cl", "--tests=n", "-o", artifacts, "-y"})
    run({"build", target})
    run({"project", "-k", "compile_commands", "-t", target, "--lsp=clangd", database})
    local args = {"check", "clang.tidy", "--compdb=" .. database}
    if not option.get("statistics") then table.insert(args, "--quiet") end
    local jobs = option.get("jobs")
    if jobs then table.insert(args, "--jobs=" .. jobs) end
    local files = option.get("files")
    if files then
      table.insert(args, "--files=" .. files)
    else
      table.insert(args, target)
    end
    run(args)
  end)
  set_menu {
    usage = "xmake tidy [options] [target]",
    description = "Analyze native C++ with Core Guidelines using an isolated LLVM build.",
    options = {
      {nil, "target", "v", "weasel_common", "Native static target to analyze.",
        values = {"weasel_common", "weasel-engine-native", "WeaselIPC", "WeaselIPCServer", "WeaselUI", "weasel-config-native", "weasel-config-ui-native"}},
      {"f", "files", "kv", nil, "Restrict analysis to source file patterns in the target."},
      {"j", "jobs", "kv", nil, "Number of parallel Clang-Tidy jobs."},
      {nil, "statistics", "k", nil, "Show suppressed-warning statistics."}
    }
  }
task_end()
