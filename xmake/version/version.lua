-- VERSION supplies the base release version. Git only adds build identity.
local cached

function base(projectdir)
  local value = assert(io.readfile(path.join(projectdir, "VERSION")), "missing VERSION"):trim()
  local major, minor, patch = value:match("^(%d+)%.(%d+)%.(%d+)$")
  assert(major, "VERSION must contain major.minor.patch")
  for _, component in ipairs({major, minor, patch}) do
    assert(tonumber(component) <= 65535 and
           (component == "0" or component:sub(1, 1) ~= "0"),
           "VERSION components must be canonical unsigned 16-bit integers")
  end
  return value
end

function defines(projectdir)
  if cached then
    return cached
  end
  local release = base(projectdir)
  local major, minor, patch = release:match("^(%d+)%.(%d+)%.(%d+)$")
  local describe
  try {
    function()
      describe = os.iorunv("git", {"-C", projectdir, "describe", "--tags", "--long",
        "--match", "[0-9]*.[0-9]*.[0-9]*", "--exclude", "*[^0-9.]*"}):trim()
    end
  }
  local count, commit
  if describe then
    count, commit = describe:match("^%d+%.%d+%.%d+%-(%d+)%-g(%x+)$")
  end
  count = count or "0"

  -- VS_FIXEDFILEINFO stores each component in a 16-bit word.
  assert(tonumber(count) <= 65535, "Windows build number must fit in 16 bits")
  local file = release .. "." .. count
  local product = count ~= "0" and commit and (file .. "." .. commit) or file
  -- Values are preprocessing tokens. VERSIONINFO string fields stringize them
  -- in the .rc file instead of passing nested quotes through rc.exe.
  cached = {"VERSION_MAJOR=" .. major, "VERSION_MINOR=" .. minor, "VERSION_PATCH=" .. patch,
            "VERSION_BUILD=" .. count, "FILE_VERSION=" .. file, "PRODUCT_VERSION=" .. product}
  return cached
end

-- CI artifacts always identify the checked-out commit, including tagged builds.
function artifact_version(projectdir)
  local file
  for _, define in ipairs(defines(projectdir)) do
    file = file or define:match("^FILE_VERSION=(.+)$")
  end
  local commit = os.iorunv("git", {"-C", projectdir, "rev-parse", "--short", "HEAD"}):trim()
  return assert(file) .. "." .. commit
end
