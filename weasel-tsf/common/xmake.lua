target("weasel-tsf-common")
  set_kind("static")
  set_policy("build.optimization.lto", is_mode("release"))
  add_files("*.ccm", "../candidate/tsf_candidate_presentation.ccm",
            "../composition/tsf_composition_lifetime.ccm",
            "../input/tsf_sink_subscription.ccm", {public = true})
  add_files("*.cc")
  add_rules("weasel.cxx", {bridge = "style"})
  on_load(function(target)
    -- Xmake 3.1.3 tracks module sources and compiler flags, but not
    -- textual includes when deciding whether to rebuild a BMI.
    -- Make the manifest content part of this module's compilation key.
    local manifest = path.join(os.projectdir(), "weasel-rs", "weasel-core", "native-messages.inc")
    local fingerprint = hash.sha256(manifest)
    target:fileconfig_add(path.join("weasel-tsf", "common", "localization.ccm"), {
      defines = "WEASEL_NATIVE_MESSAGES_FINGERPRINT=sha256_" .. fingerprint
    })
  end)
target_end()
