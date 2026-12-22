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

function makensis(value)
  import("lib.detect.find_tool")
  local names = {"Bin/makensis.exe", "makensis.exe"}
  local program
  if value then
    program = explicit_program(value, names, "makensis")
  else
    -- NSIS uses /VERSION, not --version. Refresh cached negative lookups so
    -- a package installed since the previous build is found immediately.
    local tool = find_tool("makensis", {force = true, check = "/VERSION"})
    program = tool and tool.program or from_directory(os.getenv("NSISDIR"), names)
    if not program then
      for _, key in ipairs({"ProgramFiles(x86)", "ProgramFiles"}) do
        local base = os.getenv(key)
        program = base and from_directory(path.join(base, "NSIS"), names)
        if program then break end
      end
    end
  end
  assert(program, "NSIS not found: put makensis on PATH or pass --makensis=PATH")
  os.iorunv(program, {"/VERSION"})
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
