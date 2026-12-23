-- One host toolchain for formatting, checking and module-aware analysis.
import("core.package.package", {alias = "core_package"})
import("core.base.task")
import("private.action.require.impl.repository")
import("private.action.require.impl.install_packages")

function version()
  return "23.1.4"
end

function bindir()
  local function installed()
    local manifests = os.files(path.join(core_package.installdir(), "l", "llvm", version(), "*", "manifest.txt"))
    table.sort(manifests)
    for _, file in ipairs(manifests) do
      local manifest = io.load(file)
      if manifest and manifest.plat == os.host() and manifest.arch == os.arch() then
        local bin = path.join(path.directory(file), "bin")
        local suffix = os.host() == "windows" and ".exe" or ""
        if os.isfile(path.join(bin, "clang-format" .. suffix)) and
           os.isfile(path.join(bin, "clang-tidy" .. suffix)) and
           os.isfile(path.join(bin, "clang-cl" .. suffix)) then
          return bin
        end
      end
    end
  end
  local bin = installed()
  if not bin then
    -- A fresh CI runner has no global Xmake package repository yet.
    -- Match the bootstrap performed by xmake require before installing.
    if not repository.pulled() then
      task.run("repo", {update = true})
    end
    local require = "llvm " .. version()
    install_packages({require}, {requires_extra = {[require] = {system = false, host = true}}})
    bin = installed()
  end
  assert(bin, "Xmake-managed LLVM " .. version() .. " is missing its required tools")
  return bin
end

function program(name)
  return path.join(bindir(), name .. (os.host() == "windows" and ".exe" or ""))
end
