-- Keep all consumers on the same target architecture and runtime directory.
local triples = {
  x86 = "i686-pc-windows-msvc",
  x64 = "x86_64-pc-windows-msvc",
  arm64 = "aarch64-pc-windows-msvc"
}

function rust_triple(arch)
  return assert(triples[arch], "unsupported Windows Rust architecture: " .. arch)
end

function output_dir(root, arch)
  local output = path.join(root, "output")
  if arch == "x86" then return path.join(output, "Win32") end
  if arch == "arm64" then return path.join(output, "ARM64") end
  assert(arch == "x64", "unsupported Windows application architecture: " .. arch)
  return output
end
