-- Runtime package manager is an independent, pinned upstream release.
-- All assets are checked both after download and before reuse from the cache.
local version = "v0.1.7"
local release = "https://github.com/rime-rs/plum-rs/releases/download/" .. version .. "/"
local binaries = {
  x86 = {"rime-install-i686-pc-windows-msvc.exe", "59ba2cac4b818c8ae1419defe79f2422cdc4b5a579cce411add9231eabc87f67"},
  x64 = {"rime-install-x86_64-pc-windows-msvc.exe", "a1b1afb3af26157fcf8758b49e74445d7947f26cfbf4cff73e6d09ef3c707327"},
  arm64 = {"rime-install-aarch64-pc-windows-msvc.exe", "3d83607375f2c092930b8cc536376ab74b906037431a3a661094b35491bb8839"}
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