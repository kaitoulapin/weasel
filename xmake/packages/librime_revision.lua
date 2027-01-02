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

-- Delivery is independent of the pinned commit: a stable tag and HEAD can
-- eventually refer to the same snapshot while requiring different features.
function delivery()
  local selected = os.getenv("WEASEL_LIBRIME_DELIVERY")
  if selected and selected ~= "" then
    assert(selected == "stable" or selected == "nightly", "librime delivery must be stable or nightly")
    return selected
  end
  local requested = os.getenv("WEASEL_LIBRIME_REVISION")
  -- An explicitly pinned historical revision remains reproducible without
  -- requiring a feature it may predate. CI always specifies its delivery.
  return requested and requested ~= "" and "stable" or "nightly"
end

function messagepack_cache()
  return delivery() == "nightly" and "y" or "n"
end

function resolve()
  if revision then return revision end
  local requested = os.getenv("WEASEL_LIBRIME_REVISION")
  if requested and requested ~= "" then
    -- The delivery plan passes the already resolved immutable snapshot.
    revision = checked_revision(requested)
  else
    revision = resolve_delivery(delivery())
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
  info.configs.messagepack_cache = messagepack_cache()
end

function selected_revision(package)
  local pinned = package:config("source_revision")
  local selected = package:commit() or package:version_str()
  assert(type(pinned) == "string" and #pinned == 40 and pinned:match("^%x+$") and
         pinned == package:requireinfo().version and pinned == selected,
         "librime must use an exact source revision")
  return pinned
end
