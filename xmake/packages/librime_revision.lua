-- Resolve once per Xmake process. Packaging and CI pass a common snapshot to
-- child processes so all architectures use identical source.
local revision

-- Match the published SDK pinned by librime-sys-xbuild 0.5.0-xbuild.9.
-- Pin the peeled commit, not a moving tag or a newly published release.
local stable = {
  tag = "1.19.2-xbuild.1",
  revision = "4b04c6e7071e978b95fd185f52256e3464ea051c",
}

local function checked_revision(value)
  assert(value and #value == 40 and value:match("^%x+$"),
         "Cannot resolve the Rabbit source revision; expected a full Git SHA")
  return value:lower()
end

function resolve_delivery(delivery)
  if delivery == "stable" then
    return checked_revision(stable.revision), stable.tag
  end
  assert(delivery == "nightly", "librime delivery must be stable or nightly")
  local remote = os.iorunv("git", {"ls-remote", "--exit-code",
    "https://github.com/kaitoulapin/librime.git", "refs/heads/rabbit"})
  return checked_revision(remote:match("^(%x+)%s+refs/heads/rabbit%s*$")), "rabbit HEAD"
end

function resolve()
  if revision then return revision end
  local requested = os.getenv("WEASEL_LIBRIME_REVISION")
  if requested and requested ~= "" then
    -- The delivery plan passes the already resolved immutable snapshot.
    revision = checked_revision(requested)
  else
    local delivery = os.getenv("WEASEL_LIBRIME_DELIVERY")
    revision = resolve_delivery((delivery and delivery ~= "") and delivery or "nightly")
  end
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
