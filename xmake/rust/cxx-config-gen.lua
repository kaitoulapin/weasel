-- Generate C++ only with the exact CXX release pinned by Cargo.
-- The actual C++ bridge is compiled by Xmake, not by a second project.
function generate(crate, source_file, bridge)
  import("lib.detect.find_tool")
  local root = os.projectdir()
  local lock = io.readfile(path.join(root, "rust", "Cargo.lock"))
  local version = assert(lock:match('name = "cxx"\r?\nversion = "([^"]+)"'), "missing CXX lock entry")
  local toolroot = path.join(root, "build", "cxxbridge-" .. version)
  local program = path.join(toolroot, "bin", os.host() == "windows" and "cxxbridge.exe" or "cxxbridge")
  if not os.isfile(program) then
    local cargo = assert(find_tool("cargo"), "install Rust with rustup")
    os.vrunv(cargo.program, {"install", "cxxbridge-cmd", "--locked", "--version", "=" .. version, "--root", toolroot})
  end
  local source = path.join(root, "rust", crate, "src", source_file)
  local output = path.join(root, "build", "cxx-" .. bridge .. "-generated")
  local header = path.join(output, "weasel_" .. bridge .. "_bridge.h")
  local cpp = path.join(output, "weasel_" .. bridge .. "_bridge.cc")
  local stamp = path.join(output, ".fingerprint")
  local fingerprint = version .. ":" .. hash.sha256(source)
  if not os.isfile(header) or not os.isfile(cpp) or not os.isfile(stamp) or io.readfile(stamp) ~= fingerprint then
    os.mkdir(output)
    local header_text = os.iorunv(program, {source, "--header"})
    io.writefile(header, header_text)
    local cpp_text = os.iorunv(program, {source})
    io.writefile(cpp, cpp_text)
    io.writefile(stamp, fingerprint)
  end
  return output, cpp
end
