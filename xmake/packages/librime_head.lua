-- Resolve once per Xmake process. Packaging and CI pass a common snapshot to
-- child processes so all architectures use identical source.
local revision

function resolve()
  if revision then return revision end
  local requested = os.getenv("WEASEL_LIBRIME_REVISION")
  if not requested or requested == "" then
    local remote = os.iorunv("git", {"ls-remote", "--exit-code",
      "https://github.com/kaitoulapin/librime.git", "refs/heads/rabbit"})
    requested = remote:match("^(%x+)%s+refs/heads/rabbit%s*$")
  end
  assert(requested and #requested == 40 and requested:match("^%x+$"),
         "Cannot resolve the Rabbit HEAD commit; expected a full Git SHA")
  revision = requested:lower()
  return revision
end

-- Xmake abbreviates versions classified as Git commits to eight characters.
-- Preserve the immutable full SHA in the requirement and cache configuration.
function pin(package)
  local pinned = resolve()
  local info = package:requireinfo()
  info.version = pinned
  info.configs = info.configs or {}
  info.configs.source_revision = pinned
end

function selected_revision(package)
  local pinned = package:config("source_revision")
  local selected = package:commit() or package:version_str()
  assert(type(pinned) == "string" and #pinned == 40 and pinned:match("^%x+$") and
         pinned == package:requireinfo().version and pinned == selected,
         "librime must use an exact source revision")
  return pinned
end
