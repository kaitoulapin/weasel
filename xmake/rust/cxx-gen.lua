-- Generate C++ only with the exact CXX release pinned by Cargo.
-- The actual C++ bridge is compiled by Xmake, not by a second project.
function generate(crate, source_file, bridge)
  import("lib.detect.find_tool")
  local root = os.projectdir()
  local lock = io.readfile(path.join(root, "weasel-rs", "Cargo.lock"))
  local version = assert(lock:match('name = "cxx"\r?\nversion = "([^"]+)"'), "missing CXX lock entry")
  local toolroot = path.join(root, "build", "cxxbridge-" .. version)
  local program = path.join(toolroot, "bin", os.host() == "windows" and "cxxbridge.exe" or "cxxbridge")
  if not os.isfile(program) then
    local cargo = assert(find_tool("cargo"), "install Rust with rustup")
    os.vrunv(cargo.program, {"install", "cxxbridge-cmd", "--locked", "--version", "=" .. version, "--root", toolroot})
  end
  local source = path.join(root, "weasel-rs", crate, "src", source_file)
  local output = path.join(root, "build", "cxx-" .. bridge .. "-generated")
  local runtime_header = path.join(output, "rust", "cxx.h")
  local header = path.join(output, "weasel_" .. bridge .. "_bridge.h")
  local cpp = path.join(output, "weasel_" .. bridge .. "_bridge.cc")
  local stamp = path.join(output, ".fingerprint")
  local fingerprint = version .. ":native-bridge:" .. hash.sha256(source)
  if not os.isfile(runtime_header) or not os.isfile(header) or not os.isfile(cpp) or not os.isfile(stamp) or io.readfile(stamp) ~= fingerprint then
    os.mkdir(path.directory(runtime_header))
    local runtime_text = os.iorunv(program, {"--header"})
    io.writefile(runtime_header, runtime_text)
    local header_text = os.iorunv(program, {source, "--cfg", 'feature="native-bridge"', "--header"})
    io.writefile(header, header_text)
    local cpp_text = os.iorunv(program, {source, "--cfg", 'feature="native-bridge"'})
    io.writefile(cpp, cpp_text)
    io.writefile(stamp, fingerprint)
  end
  return output, cpp
end


function generate_for(target, rule_name)
  local bridge = assert(target:extraconf("rules", rule_name or "weasel.cxx", "bridge"), "missing CXX bridge")
  local sources = {
    engine = {"weasel-engine", "ffi/bridge.rs"},
    ipc_client = {"weasel-ipc", "ffi/client.rs"},
    ipc_test_client = {"weasel-ipc", "ffi/test_client.rs"},
    style = {"weasel-core", "ffi/style_bridge.rs"},
    layout = {"weasel-core", "ffi/layout_bridge.rs"},
    server = {"weasel-server", "ffi/startup.rs"},
    desktop = {"weasel-server", "desktop/bridge.rs"},
    graphics = {"weasel-platform", "graphics.rs"},
    panel = {"weasel-platform", "window/panel.rs"},
    render = {"weasel-platform", "render_bridge.rs"}
  }
  local outputs, files = {}, {}
  for _, name in ipairs(type(bridge) == "table" and bridge or {bridge}) do
    local source = assert(sources[name], "unknown CXX bridge " .. name)
    local output, cpp = generate(source[1], source[2], name)
    table.insert(outputs, output)
    table.insert(files, cpp)
  end
  return outputs, files
end
