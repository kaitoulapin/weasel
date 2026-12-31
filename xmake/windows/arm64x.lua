-- This PE forwarder exports the corresponding TSF implementation in each view.
target("weasel-tsf-arm64x")
  set_kind("phony")
  set_default(false)
  add_deps("weasel-tsf")
  on_build(function(target)
    local root = os.projectdir()
    local src = path.join(root, "weasel-tsf", "arm64x_wrapper")
    local dir = path.absolute(path.join(target:objectdir(), "wrapper"))
    os.mkdir(dir)
    -- A phony target does not resolve compiler/linker programs itself. Reuse
    -- the native TSF dependency's selected MSVC paths and environment.
    local tsf = assert(target:dep("weasel-tsf"))
    local cl = assert(tsf:tool("cxx"))
    local link = assert(tsf:tool("sh"))
    local envs = assert(tsf:toolchain("msvc")):runenvs()
    local function run(tool, args)
      os.vrunv(tool, args, {curdir = dir, envs = envs})
    end
    local native = path.join(src, "weasel_tsf_arm64.def")
    local ec = path.join(src, "weasel_tsf_x64.def")
    local dummy = path.join(src, "dummy.c")
    run(cl, {"/nologo", "/c", "/Fodummy.obj", dummy})
    run(cl, {"/nologo", "/c", "/arm64EC", "/Fodummy_x64.obj", dummy})
    run(link, {"/lib", "/machine:arm64ec", "/def:" .. ec, "/out:ec.lib", "/ignore:4104"})
    run(link, {"/lib", "/machine:arm64", "/def:" .. native, "/out:native.lib", "/ignore:4104"})
    run(link, {"/dll", "/noentry", "/machine:arm64x", "/defArm64Native:" .. native,
      "/def:" .. ec, "/out:weaselARM64X.dll", "dummy.obj", "dummy_x64.obj", "ec.lib", "native.lib",
      "/ignore:4104"})
    os.cp(path.join(dir, "weaselARM64X.dll"), path.join(root, "output"))
  end)
target_end()