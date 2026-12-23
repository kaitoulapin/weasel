#pragma once
#include <gtest/gtest.h>
#include <rime_api.h>

namespace weasel::test {
struct SnapshotFake {
  bool available = true;
  bool composing = true, preview = true, empty_menu = false;
  bool extended = false, partial_offset = false;
  int labels = 0;
  int commits = 0, contexts = 0, statuses = 0;
  int freed_commits = 0, freed_contexts = 0, freed_statuses = 0;
};
inline SnapshotFake snapshots;
inline char fake_preedit[] = "a\xE4\xB8\xAD";
inline char extended_preedit[] = "a\xE4\xB8\xAD\xF0\x9F\x98\x80";
inline char fake_preview[] = "preview";
inline char fake_label[] = "\xE4\xB8\x80";
inline char fake_key[] = {static_cast<char>(0xe9), 0};
inline char fake_text[] = "candidate\\\t";
inline char fake_comment[] = "comment\n";
inline char fake_schema[] = "fixture";
inline RimeCandidate fake_candidates[] = {
    {fake_text, fake_comment, nullptr},
    {fake_text, nullptr, nullptr},
};
inline char* fake_labels[] = {fake_label, nullptr};
inline Bool FakeGetContext(RimeSessionId, RimeContext* context) {
  ++snapshots.contexts;
  EXPECT_EQ(context->data_size,
            sizeof(RimeContext) - sizeof(context->data_size));
  if (!snapshots.available)
    return False;
  context->composition.preedit =
      snapshots.extended ? extended_preedit : fake_preedit;
  context->composition.length = snapshots.extended ? 8 : 4;
  context->composition.sel_start = 1;
  context->composition.sel_end = snapshots.extended ? 8 : 4;
  context->composition.cursor_pos =
      snapshots.partial_offset ? 2 : context->composition.sel_end;
  context->commit_text_preview = snapshots.preview ? fake_preview : nullptr;
  context->menu.page_size = 2;
  context->menu.num_candidates = snapshots.empty_menu ? 0 : 2;
  context->menu.candidates = fake_candidates;
  context->menu.highlighted_candidate_index = 1;
  context->menu.page_no = 3;
  context->menu.is_last_page = True;
  context->select_labels = snapshots.labels == 0 ? fake_labels : nullptr;
  context->menu.select_keys = snapshots.labels < 2 ? fake_key : nullptr;
  return True;
}
inline Bool FakeFreeContext(RimeContext*) {
  ++snapshots.freed_contexts;
  return True;
}
inline Bool FakeGetCommit(RimeSessionId, RimeCommit* commit) {
  ++snapshots.commits;
  EXPECT_EQ(commit->data_size, sizeof(RimeCommit) - sizeof(commit->data_size));
  if (!snapshots.available)
    return False;
  commit->text = fake_text;
  return True;
}
inline Bool FakeFreeCommit(RimeCommit*) {
  ++snapshots.freed_commits;
  return True;
}
inline Bool FakeGetStatus(RimeSessionId, RimeStatus* status) {
  ++snapshots.statuses;
  EXPECT_EQ(status->data_size, sizeof(RimeStatus) - sizeof(status->data_size));
  if (!snapshots.available)
    return False;
  status->schema_id = fake_schema;
  status->schema_name = fake_schema;
  status->is_ascii_mode = True;
  status->is_composing = snapshots.composing ? True : False;
  status->is_simplified = True;
  status->is_ascii_punct = True;
  return True;
}
inline Bool FakeFreeStatus(RimeStatus*) {
  ++snapshots.freed_statuses;
  return True;
}

}  // namespace weasel::test
