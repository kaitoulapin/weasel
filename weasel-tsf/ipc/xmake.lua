target("weasel-tsf-ipc")
  add_defines("WIN32_LEAN_AND_MEAN")
  add_deps("weasel-tsf-common")
  set_kind("static")
  set_policy("build.optimization.lto", is_mode("release"))
  add_files("*.cc")
  add_files("response_parser.ccm", "archive_reader.ccm", "client.ccm", {public = true})
  add_rules("weasel.cxx", {bridge = "ipc_client"})

