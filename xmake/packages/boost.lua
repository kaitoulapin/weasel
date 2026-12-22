rule("weasel.boost-wide-serialization")
  on_load(function (target)
    local boost = target:pkg("boost")
    -- Xrepo builds wserialization with serialization, but does not export
    -- the former as a link name. Weasel IPC uses wide text archives.
    local libs = os.files(path.join(boost:installdir(), "lib", "*boost_wserialization*.lib"))
    assert(#libs == 1, "expected one Boost wide serialization library")
    target:add("links", path.basename(libs[1]))
  end)
rule_end()
