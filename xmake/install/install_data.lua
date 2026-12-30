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
    assert(os.iorunv("git", {"-C", dir, "rev-parse", "HEAD"}):trim() == revision,
           "unexpected bundled preset revision: " .. repo)
    io.writefile(marker, revision)
  end
  -- A stamp is not proof that the checkout still contains the pinned source.
  assert(io.readfile(marker):trim() == revision and
         os.iorunv("git", {"-C", dir, "rev-parse", "HEAD"}):trim() == revision and
         os.iorunv("git", {"-C", dir, "status", "--porcelain", "--untracked-files=no"}):trim() == "",
         "bundled preset cache does not match pinned source: " .. repo)
  return dir
end
local function stage_origin(cache, dest)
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
  -- Keep the Rabbit candidate-count default for either schema bundle.
  local config = path.join(data, "default.yaml")
  local yaml = assert(io.readfile(config), "missing bundled default.yaml")
  local patched, count = yaml:gsub("(\nmenu:\r?\n  page_size: )5(\r?\n)", function(prefix, newline)
    return prefix .. "6" .. newline
  end)
  assert(count == 1, "unexpected bundled default.yaml menu/page_size")
  io.writefile(config, patched)
end

-- Bundle the complete, immutable Rime Ice release, rather than a moving HEAD.
local version = "2026.06.30"
local sha256 = "675d23b070be00e1b800f9a6db033ef98f4493cd5b568ed8aa3b3541769c46ac"
local url = "https://github.com/iDvel/rime-ice/releases/download/" .. version .. "/full.zip"

local function fetch(cache)
  import("net.http")
  local dir = path.join(cache, "rime-ice", version)
  os.mkdir(dir)
  local archive = path.join(dir, "full.zip")
  if not os.isfile(archive) or hash.sha256(archive) ~= sha256 then
    local temporary = archive .. ".download"
    try {
      function()
        print("Downloading Rime Ice " .. version)
        http.download(url, temporary)
        assert(hash.sha256(temporary) == sha256, "Rime Ice SHA-256 mismatch")
        os.mv(temporary, archive)
      end,
      catch {function(errors) raise(errors) end},
      finally {function() os.tryrm(temporary) end}
    }
  end
  assert(hash.sha256(archive) == sha256, "unverified Rime Ice archive")
  return archive
end

local function stage_ice(cache, dest, sevenzip)
  local data = path.join(dest, "data")
  os.mkdir(data)
  -- Keep Weasel settings and desktop schemas. Omit Squirrel's frontend
  -- configuration and the mobile-only nine-key scheme and its private Lua filter.
  os.execv(sevenzip, {"x", "-y", "-o" .. data, fetch(cache),
    "-x!squirrel.yaml", "-x!t9.schema.yaml", "-x!lua/t9_preedit.lua"})
  os.mv(path.join(data, "LICENSE"), path.join(dest, "COPYING-rime-ice.txt"))
  for _, name in ipairs({"weasel.yaml", "rime_ice.schema.yaml", "rime_ice.dict.yaml", "lua/lunar.db"}) do
    assert(os.isfile(path.join(data, name)), "missing Rime Ice resource: " .. name)
  end
  -- Keep upstream defaults except the candidate count and mobile-only T9.
  local config = path.join(data, "default.yaml")
  local yaml = assert(io.readfile(config), "missing Rime Ice default.yaml")
  local patched, count = yaml:gsub("(\nmenu:\r?\n  page_size: )5([ \t]+#[^\r\n]*\r?\n)", function(prefix, suffix)
    return prefix .. "6" .. suffix
  end)
  assert(count == 1, "unexpected Rime Ice default.yaml menu/page_size")
  patched, count = patched:gsub("(\r?\n)  %- schema: t9[ \t]+#[^\r\n]*\r?\n", "%1")
  assert(count == 1, "unexpected Rime Ice default.yaml T9 scheme entry")
  patched, count = patched:gsub("(\r?\n)  #[^\r\n]*t9[^\r\n]*\r?\n", "%1")
  assert(count == 1, "unexpected Rime Ice default.yaml T9 scheme comment")
  io.writefile(config, patched)

  -- The Rabbit quote processor is independent of Wanxiang; only Chinese
  -- input schemes with a punctuator receive it. Keep the original order.
  local module = path.join(os.projectdir(), "resource", "rime", "lua", "rabbit", "smart_corner_quotes.lua")
  local target = path.join(data, "lua", "rabbit", "smart_corner_quotes.lua")
  os.mkdir(path.directory(target))
  os.cp(module, target)
  local schemas = os.files(path.join(data, "double_pinyin*.schema.yaml"))
  assert(#schemas == 7, "unexpected Rime Ice double-pinyin scheme list")
  table.insert(schemas, path.join(data, "rime_ice.schema.yaml"))
  for _, schema in ipairs(schemas) do
    local original = assert(io.readfile(schema), "missing Rime Ice schema: " .. schema)
    local updated, replacements = original:gsub("(\r?\n)(    %- punctuator\r?\n)", function(newline, punctuator)
      return newline .. "    - lua_processor@*rabbit.smart_corner_quotes" .. newline .. punctuator
    end)
    assert(replacements == 1, "unexpected Rime Ice processor list: " .. schema)
    io.writefile(schema, updated)
  end
end

function flavors(value)
  if value == "all" then return {"origin", "ice"} end
  assert(value == "origin" or value == "ice", "unsupported input scheme bundle: " .. tostring(value))
  return {value}
end

function stage(cache, dest, sevenzip, flavor)
  if flavor == "origin" then
    stage_origin(cache, dest)
  else
    assert(flavor == "ice", "unsupported input scheme bundle")
    stage_ice(cache, dest, sevenzip)
  end
end
