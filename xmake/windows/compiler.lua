-- Optimize only final native links; static libraries must not receive /OPT.
rule("weasel.native-link")
  on_load(function(target)
    if is_mode("release") and (target:is_binary() or target:is_shared()) then
      target:set("strip", "debug")
      if target:is_binary() then
        target:add("ldflags", "/INCREMENTAL:NO")
      else
        target:add("shflags", "/INCREMENTAL:NO")
      end
    end
  end)
rule_end()
