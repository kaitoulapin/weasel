-- Runtime package manager is an independent, pinned upstream release.
-- All assets are checked both after download and before reuse from the cache.
local version = "v0.1.8"
local release = "https://github.com/rime-rs/plum-rs/releases/download/" .. version .. "/"
local binaries = {
  x86 = {"rime-install-i686-pc-windows-msvc.exe", "62a9e667ce0c168b3925673533d978d32b8fe3eebf2615120b3d2cacf719d838"},
  x64 = {"rime-install-x86_64-pc-windows-msvc.exe", "5dbc5ff630e88e18a4495199373229066211fd3e830bfea4d2a8a7a6a5acdfc0"},
  arm64 = {"rime-install-aarch64-pc-windows-msvc.exe", "26be495cbaf22d11349cc1694e0505acc3ba05e024909c2ab65fa46533314938"}
}
local license = {"LICENSE.txt", "ea8af5e789cb2d4e9b10bce3874982ade163b749b6bfbdb32e2df21c4d106de1"}

local function fetch(cache, asset)
  import("net.http")
  local dir = path.join(cache, "plum-rs", version)
  os.mkdir(dir)
  local file = path.join(dir, asset[1])
  if not os.isfile(file) or hash.sha256(file) ~= asset[2] then
    local temporary = file .. ".download"
    try {
      function()
        http.download(release .. asset[1], temporary)
        assert(hash.sha256(temporary) == asset[2], "plum-rs SHA-256 mismatch: " .. asset[1])
        os.mv(temporary, file)
      end,
      catch {function(errors) raise(errors) end},
      finally {function() os.tryrm(temporary) end}
    }
  end
  assert(os.isfile(file) and hash.sha256(file) == asset[2], "unverified plum-rs release asset: " .. asset[1])
  return file
end

function stage_one(cache, dest, arch)
  os.mkdir(dest)
  os.cp(fetch(cache, assert(binaries[arch], "unsupported plum-rs architecture: " .. arch)),
        path.join(dest, "rime-install.exe"))
  os.cp(fetch(cache, license), path.join(dest, "COPYING-plum-rs.txt"))
end

function stage_all(cache, dest)
  -- NSIS selects the corresponding native program at installation time.
  local payload = path.join(dest, "plum-rs")
  for _, arch in ipairs({"x86", "x64", "arm64"}) do
    local dir = path.join(payload, arch)
    os.mkdir(dir)
    os.cp(fetch(cache, binaries[arch]), path.join(dir, "rime-install.exe"))
  end
  os.cp(fetch(cache, license), path.join(dest, "COPYING-plum-rs.txt"))
end