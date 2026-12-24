task("sync-version")
  set_category("project")
  set_menu {
    usage = "xmake sync-version",
    description = "Sync the Rust workspace version and lockfile from VERSION."
  }
  on_run(function()
    import("lib.detect.find_tool")
    local root = os.projectdir()
    local versions = import("version", {rootdir = path.join(root, "xmake", "version")})
    local base = versions.base(root)
    local cargo = assert(find_tool("cargo"), "install Rust with rustup (Cargo is required)")
    local manifest = path.join(root, "weasel-rs", "Cargo.toml")
    local lockfile = path.join(root, "weasel-rs", "Cargo.lock")
    local original = assert(io.readfile(manifest), "missing Rust workspace manifest")
    local old_lock = assert(io.readfile(lockfile), "missing Rust workspace lockfile")
    local header, body = original:match("^(.-%[workspace%.package%][ \t]*\r?\n)(.*)$")
    assert(header, "missing [workspace.package] in weasel-rs/Cargo.toml")
    local updated, replaced = body:gsub('^(version[ \t]*=[ \t]*")[^"]+(")', function(left, right)
      return left .. base .. right
    end)
    assert(replaced == 1, "expected version as the first key of [workspace.package]")
    local changed = updated ~= body
    if changed then
      io.writefile(manifest, header .. updated)
    end
    try {
      function()
        -- Keep third-party packages pinned when only the workspace version changes.
        os.vrunv(cargo.program, {"update", "--workspace", "--manifest-path", manifest})
      end,
      catch {
        function(err)
          if changed then
            io.writefile(manifest, original)
          end
          if io.readfile(lockfile) ~= old_lock then
            io.writefile(lockfile, old_lock)
          end
          raise(err)
        end
      }
    }
    print("Rust workspace version: " .. base)
  end)
task_end()
