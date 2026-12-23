task("clippy")
  set_category("plugin")
  on_run(function()
    import("core.base.task")
    task.run("build", {targets = {"weasel-rust-clippy"}})
  end)
  set_menu {
    usage = "xmake clippy",
    description = "Check all supported Rust workspace targets and features using the configured architecture."
  }
task_end()
