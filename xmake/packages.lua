-- Register platform dependencies and their associated build rules.
-- Boost is only an independent compatibility oracle for native tests.
if has_config("tests") then
  add_requires("boost 1.92.0", {system = false, configs = {
    runtimes = "MT", cmake = true, filesystem = false, serialization = true, thread = false
  }})
end

includes("packages/librime-sdk.lua", "packages/winsparkle-sdk.lua", "packages/wil.lua")

-- Match librime's GoogleTest release. Only test targets link it.
if has_config("tests") then
  add_requires("gtest v1.18.0", {system = false, configs = {runtimes = "MT", shared = false, gmock = false, main = false}})
end
