-- Register platform dependencies and their associated build rules.
includes("packages/librime-sdk.lua", "packages/winsparkle-sdk.lua", "packages/wil.lua")

-- Match librime's GoogleTest release. Only test targets link it.
if has_config("tests") then
  add_requires("gtest v1.18.0", {system = false, configs = {shared = false, gmock = false, main = false}})
end
