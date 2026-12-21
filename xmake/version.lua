-- Git tags supply development versions. Keep VERSION in sync with releases
-- so archives and shallow checkouts without a reachable tag can also build.
local cached

function defines(projectdir)
  if cached then
    return cached
  end
  local describe, base
  try {
    function()
      describe = os.iorunv("git", {"-C", projectdir, "describe", "--tags", "--long",
        "--match", "[0-9]*.[0-9]*.[0-9]*", "--exclude", "*[^0-9.]*"}):trim()
    end
  }
  local major, minor, patch, count, commit
  if describe then
    major, minor, patch, count, commit =
      describe:match("^(%d+)%.(%d+)%.(%d+)%-(%d+)%-g(%x+)$")
  end
  if major then
    base = table.concat({major, minor, patch}, ".")
  else
    base = assert(io.readfile(path.join(projectdir, "VERSION")), "missing VERSION"):trim()
    major, minor, patch = base:match("^(%d+)%.(%d+)%.(%d+)$")
    assert(major, "VERSION must contain major.minor.patch")
    count = "0"
  end

  -- VS_FIXEDFILEINFO stores each component in a 16-bit word.
  for _, number in ipairs({major, minor, patch, count}) do
    assert(tonumber(number) <= 65535, "Windows version components must fit in 16 bits")
  end
  local file = base .. "." .. count
  local product = count ~= "0" and commit and (file .. "." .. commit) or file
  -- Values are preprocessing tokens. VERSIONINFO string fields stringize them
  -- in the .rc file instead of passing nested quotes through rc.exe.
  cached = {"VERSION_MAJOR=" .. major, "VERSION_MINOR=" .. minor, "VERSION_PATCH=" .. patch,
            "VERSION_BUILD=" .. count, "FILE_VERSION=" .. file, "PRODUCT_VERSION=" .. product}
  return cached
end
