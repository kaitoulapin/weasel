-- Authenticode uses an explicitly selected certificate in CurrentUser\My.
-- No private keys or passwords are passed to Xmake or Inno Setup.
function settings()
  local thumbprint = os.getenv("WEASEL_SIGNING_CERT_THUMBPRINT")
  if not thumbprint or thumbprint == "" then
    assert(os.getenv("WEASEL_SIGNING_REQUIRE_TRUST") ~= "1", "signing certificate is required")
    return nil
  end
  thumbprint = thumbprint:gsub("%s", ""):upper()
  assert(#thumbprint == 40 and thumbprint:match("^%x+$"), "invalid signing certificate thumbprint")
  import("tools", {rootdir = path.join(os.projectdir(), "xmake", "install")})
  return {thumbprint = thumbprint, program = tools.signtool(os.getenv("WEASEL_SIGNTOOL")),
    verify_trust = os.getenv("WEASEL_SIGNING_REQUIRE_TRUST") == "1"}
end

local function arguments(config)
  return {"sign", "/s", "My", "/sha1", config.thumbprint, "/fd", "SHA256",
    "/tr", "http://timestamp.digicert.com", "/td", "SHA256"}
end

function verify(config, file)
  if config and config.verify_trust then
    os.execv(config.program, {"verify", "/pa", "/all", "/tw", file})
  end
end

function sign(config, file)
  if not config then return end
  assert(os.isfile(file), "missing signing input: " .. file)
  os.execv(config.program, table.join(arguments(config), {file}))
  verify(config, file)
end

function installer_args(config)
  if not config then return {} end
  -- $q quotes the SDK executable, and $f is the quoted filename supplied by ISCC.
  local command = "$q" .. config.program:gsub("%$", "$$") .. "$q "
    .. table.concat(arguments(config), " ") .. " $f"
  return {"/DWEASEL_SIGNING=1", "/SRabbitAuthenticode=" .. command}
end

-- Sign only our binaries (including the Rabbit librime build). Preserve the
-- pinned third-party plum-rs and WinSparkle binaries byte-for-byte.
function names(arch, independent)
  local result = {"WeaselServer.exe", "weasel-config.exe", "rime.dll"}
  if arch ~= "x86" then table.insert(result, "weasel-config-ui.exe") end
  if independent == "y" or independent == true then table.insert(result, "weasel-renderer.exe") end
  return result
end

-- Reuse signed bytes across the Origin and Ice flavors: timestamps otherwise
-- produce different hashes. Never mutate the compiler output or SDK cache.
function stage(config, dest, arch, independent, cache)
  if not config then return end
  import("payload", {rootdir = path.join(os.projectdir(), "xmake", "install")})
  local files = table.join(names(arch, independent), payload.tsf_files(arch))
  for _, name in ipairs(files) do
    local file = path.join(dest, name)
    local digest = hash.sha256(file)
    local saved = path.join(cache, digest, name)
    if os.isfile(saved) then
      os.cp(saved, file)
      verify(config, file)
    else
      sign(config, file)
      os.mkdir(path.directory(saved))
      os.cp(file, saved)
    end
  end
end
