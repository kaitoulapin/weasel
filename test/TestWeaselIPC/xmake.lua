target("TestWeaselIPC")
  set_kind("binary")
  add_files("./*.cpp", "../test_common/ipc/legacy_request_handler.cc")
  add_deps("WeaselIPC", "WeaselIPCServer", "weasel_server_test_native")
  add_packages("weasel-librime-sdk", {includedirs = {}, sysincludedirs = {}, linkpath = true})
  add_rules("subcmd", "weasel.rime-sdk", "weasel.link-rust-server-test")
  before_build(function(target)
    local target_dir = path.join(target:targetdir(), target:name())
    if not os.exists(target_dir) then
      os.mkdir(target_dir)
    end
    target:set("targetdir", target_dir)
  end)
