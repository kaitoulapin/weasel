-- Deterministic inventory of the actual shared-data payload, not output/data.
-- Both the installer and portable archive use this identical manifest.
function write(dest)
  local entries = {}
  local function record(source, relative)
    assert(os.isfile(source), "missing managed resource: " .. source)
    local digest = hash.sha256(source):lower()
    local name = relative:gsub("\\", "/")
    assert(name:match("^[%w_.%-%/]+$"), "unsupported bundle path: " .. name)
    table.insert(entries, digest .. "\t" .. name)
  end
  for _, source in ipairs(os.files(path.join(dest, "data", "**"))) do
    record(source, path.relative(source, dest))
  end
  local renderer = path.join(dest, "weasel-renderer.exe")
  if os.isfile(renderer) then record(renderer, "weasel-renderer.exe") end
  local ice_license = path.join(dest, "docs", "COPYING-rime-ice.txt")
  if os.isfile(ice_license) then
    record(ice_license, "docs/COPYING-rime-ice.txt")
  end
  assert(#entries > 0, "empty managed resource inventory")
  table.sort(entries)
  os.mkdir(path.join(dest, "metadata"))
  io.writefile(path.join(dest, "metadata", "rabbit-bundle.manifest"),
    "rabbit-bundle-v1\n" .. table.concat(entries, "\n") .. "\n")
end
