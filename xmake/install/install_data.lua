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

function stage(cache, dest, sevenzip)
  local data = path.join(dest, "data")
  os.mkdir(data)
  -- Keep Rime Ice's Weasel settings, all schemas and their resources. Squirrel
  -- is a different frontend; Rabbit's own frontend overlay is staged separately.
  os.execv(sevenzip, {"x", "-y", "-o" .. data, fetch(cache), "-x!squirrel.yaml"})
  os.mv(path.join(data, "LICENSE"), path.join(dest, "COPYING-rime-ice.txt"))
  for _, name in ipairs({"weasel.yaml", "rime_ice.schema.yaml", "rime_ice.dict.yaml", "lua/lunar.db"}) do
    assert(os.isfile(path.join(data, name)), "missing Rime Ice resource: " .. name)
  end
  -- Only the candidate count changes; all other defaults stay upstream.
  local config = path.join(data, "default.yaml")
  local yaml = assert(io.readfile(config), "missing Rime Ice default.yaml")
  local patched, count = yaml:gsub("(\nmenu:\r?\n  page_size: )5([ \t]+#[^\r\n]*\r?\n)", function(prefix, suffix)
    return prefix .. "6" .. suffix
  end)
  assert(count == 1, "unexpected Rime Ice default.yaml menu/page_size")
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
  table.insert(schemas, path.join(data, "t9.schema.yaml"))
  for _, schema in ipairs(schemas) do
    local original = assert(io.readfile(schema), "missing Rime Ice schema: " .. schema)
    local updated, replacements = original:gsub("(\r?\n)(    %- punctuator\r?\n)", function(newline, punctuator)
      return newline .. "    - lua_processor@*rabbit.smart_corner_quotes" .. newline .. punctuator
    end)
    assert(replacements == 1, "unexpected Rime Ice processor list: " .. schema)
    io.writefile(schema, updated)
  end
end
