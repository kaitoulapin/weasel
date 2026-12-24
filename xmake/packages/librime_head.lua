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
