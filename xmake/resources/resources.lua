-- One host generator parses the TOML for both RC and C++.
-- Cargo build scripts use the same library for Rust constants and embeddings.
function generate()
  import("lib.detect.find_tool")
  local root = os.projectdir()
  local manifest = path.join(root, "resource", "icons.toml")
  local metadata = path.join(root, "weasel-rs", "weasel-server", "resources.toml")
  local package = path.join(root, "weasel-rs", "weasel-resource-build")
  local output = path.join(root, "build", "resources-generated")
  local inputs = {manifest, metadata, path.join(root, "weasel-rs", "Cargo.lock"),
                  path.join(package, "Cargo.toml")}
  table.join2(inputs, os.files(path.join(package, "src", "**.rs")))
  -- Re-emit the RC includes when icon pixels change, not only when IDs change.
  table.join2(inputs, os.files(path.join(root, "resource", "*.ico")))
  table.sort(inputs)
  local fingerprints = {}
  for _, filename in ipairs(inputs) do
    table.insert(fingerprints, hash.sha256(filename))
  end
  local fingerprint = table.concat(fingerprints, ":")
  local stamp = path.join(output, ".fingerprint")
  local complete = os.isfile(stamp) and io.readfile(stamp) == fingerprint
  for _, filename in ipairs({"weasel_icon_ids.h", "weasel_icons_server.rc.inc", "weasel_icons_tsf.rc.inc", "weasel_server.rc"}) do
    complete = complete and os.isfile(path.join(output, filename))
  end
  if not complete then
    local cargo = assert(find_tool("cargo"), "install Rust with rustup")
    os.mkdir(output)
    os.vrunv(cargo.program, {"run", "--locked", "--quiet", "--manifest-path",
      path.join(package, "Cargo.toml"), "--target-dir",
      path.join(root, "build", "icon-generator-cargo"), "--", manifest, metadata, output})
    io.writefile(stamp, fingerprint)
  end
  return output
end
