-- Resolve packaging tools before starting an architecture build. A supplied
-- directory is accepted as well as the complete executable path.
local function from_directory(directory, names)
  if directory and directory ~= "" then
    for _, name in ipairs(names) do
      local candidate = path.join(directory, name)
      if os.isfile(candidate) then
        return path.absolute(candidate)
      end
    end
  end
end

local function explicit_program(value, names, option)
  local program = path.absolute(value)
  if os.isdir(program) then
    program = from_directory(program, names)
  end
  assert(program and os.isfile(program), "invalid --" .. option .. " path: " .. value)
  return program
end

-- Inno Setup 7 is required for the native x64 installer. Prefer an existing
-- compiler; otherwise use the pinned official portable compiler in build/.
function iscc(value)
  import("lib.detect.find_tool")
  import("net.http")
  local names = {"ISCC.exe"}
  local version = "7.1.1"
  local program
  if value then
    program = explicit_program(value, names, "iscc")
  else
    local tool = find_tool("iscc", {force = true, check = "/?"})
    program = tool and tool.program
    if not program then
      for _, key in ipairs({"ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"}) do
        local base = os.getenv(key)
        if base then
          program = from_directory(path.join(base, "Inno Setup 7"), names)
            or from_directory(path.join(base, "Programs", "Inno Setup 7"), names)
        end
        if program then break end
      end
    end
    if program then
      local output = os.iorunv(program, {"/?"})
      if not output:find("Inno Setup 7", 1, true) then program = nil end
    end
    if not program then
      local cache = path.join(os.projectdir(), "build", "installer-tools")
      local dir = path.join(cache, "innosetup-" .. version)
      program = path.join(dir, "ISCC.exe")
      if not os.isfile(program) then
        local archive = path.join(cache, "innosetup-" .. version .. "-x64.exe")
        local expected = "8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0"
        os.mkdir(cache)
        if not os.isfile(archive) then
          http.download("https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x64.exe", archive)
        end
        assert(hash.sha256(archive):lower() == expected, "Inno Setup SHA256 mismatch: " .. archive)
        os.vrunv(archive, {"/PORTABLE=1", "/VERYSILENT", "/SUPPRESSMSGBOXES",
          "/NORESTART", "/SP-", "/DIR=" .. dir})
      end
    end
  end
  assert(os.isfile(program), "Inno Setup compiler not found: " .. program)
  local output = os.iorunv(program, {"/?"})
  assert(output:find("Inno Setup 7", 1, true), "Inno Setup 7 is required")
  return program
end

function sevenzip(value)
  import("lib.detect.find_tool")
  local program
  if value then
    program = explicit_program(value, {"7z.exe"}, "sevenzip")
  else
    local tool = find_tool("7z", {force = true})
    program = tool and tool.program
    if not program then
      for _, key in ipairs({"ProgramFiles", "ProgramFiles(x86)"}) do
        local base = os.getenv(key)
        program = base and from_directory(path.join(base, "7-Zip"), {"7z.exe"})
        if program then break end
      end
    end
  end
  assert(program, "7-Zip not found: put 7z on PATH or pass --sevenzip=PATH")
  os.iorunv(program, {"i"})
  return program
end

-- Search the installed Windows SDK, including on native ARM64 runners.
function signtool(value)
  import("lib.detect.find_tool")
  if value and value ~= "" then
    return explicit_program(value, {"signtool.exe"}, "signtool")
  end
  local tool = find_tool("signtool", {force = true, check = "/?"})
  if tool and tool.program and os.isfile(tool.program) then return tool.program end
  local base = os.getenv("ProgramFiles(x86)") or os.getenv("ProgramFiles")
  assert(base, "Windows SDK directory not found")
  local dirs = os.dirs(path.join(base, "Windows Kits", "10", "bin", "*"))
  table.sort(dirs, function(a, b) return a > b end)
  local hosts = os.getenv("PROCESSOR_ARCHITECTURE") == "ARM64"
    and {"arm64", "x64", "x86"} or {"x64", "x86"}
  for _, dir in ipairs(dirs) do
    for _, host in ipairs(hosts) do
      local program = from_directory(path.join(dir, host), {"signtool.exe"})
      if program then return program end
    end
  end
  raise("SignTool not found; install the Windows SDK or set WEASEL_SIGNTOOL")
end
