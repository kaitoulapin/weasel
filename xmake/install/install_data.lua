-- The seven presets previously selected by Plum, pinned for repeatable builds.
local presets = {
  {"rime-bopomofo", "6085c9a38a4a728047862b33d67eee18aa86f3b9"},
  {"rime-cangjie", "fcb3d7dd94ac1304663d575727d24d8107f6b082"},
  {"rime-essay", "aacf6d4b09294574231b56630584b62707c5aa27"},
  {"rime-luna-pinyin", "0eeea1a5e3cdb5b5367c0d3befa602cb73fa987f"},
  {"rime-prelude", "cdda3e9a58eb8e980004c69daecd7692df48c02b"},
  {"rime-stroke", "1e8fff9b9494ddec23b0cbc526bcfd8171a6fd48"},
  {"rime-terra-pinyin", "723e51bc266cf9464530c1ddedb856aa18e3da34"}
}
local function checkout(cache, repo, revision)
  local dir = path.join(cache, repo, revision)
  local marker = path.join(dir, ".weasel-source")
  if not os.isfile(marker) then
    os.mkdir(dir)
    os.vrunv("git", {"-C", dir, "init", "--quiet"})
    print("Fetching " .. repo .. " at " .. revision)
    os.execv("git", {"-C", dir, "fetch", "--progress", "--depth=1",
      "https://github.com/rime/" .. repo .. ".git", revision})
    os.vrunv("git", {"-C", dir, "checkout", "--quiet", "--detach", "FETCH_HEAD"})
    io.writefile(marker, revision)
  end
  return dir
end
function stage(cache, dest)
  local data = path.join(dest, "data")
  os.mkdir(data)
  for _, preset in ipairs(presets) do
    local dir = checkout(cache, preset[1], preset[2])
    for _, glob in ipairs({"*.yaml", "*.txt", "*.gram", "opencc/*.json", "opencc/*.ocd*", "opencc/*.txt"}) do
      for _, file in ipairs(os.files(path.join(dir, glob))) do
        local name = path.filename(file)
        if name ~= "recipe.yaml" and not name:endswith(".recipe.yaml") and not name:endswith(".custom.yaml") then
          local target = path.join(data, path.relative(file, dir))
          os.mkdir(path.directory(target))
          os.cp(file, target)
        end
      end
    end
  end
  -- Candidate count is a Rime default, not a frontend style. Customize only
  -- the staged copy; scheme-specific and user patches can still override it.
  local config = path.join(data, "default.yaml")
  local yaml = assert(io.readfile(config), "missing bundled default.yaml")
  local patched, count = yaml:gsub("(\nmenu:\r?\n  page_size: )5(\r?\n)", function(prefix, newline)
    return prefix .. "6" .. newline
  end)
  assert(count == 1, "unexpected bundled default.yaml menu/page_size")
  io.writefile(config, patched)
end
