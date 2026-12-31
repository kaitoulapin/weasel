#include <ipc/client.h>
#include "../test-common/ipc/legacy_protocol.h"
#include <gtest/gtest.h>
#include <cstddef>

import std;

TEST(IpcProtocol, CommandIdsRemainStable) {
  constexpr std::array commands{WEASEL_IPC_ECHO,
                                WEASEL_IPC_START_SESSION,
                                WEASEL_IPC_END_SESSION,
                                WEASEL_IPC_PROCESS_KEY_EVENT,
                                WEASEL_IPC_SHUTDOWN_SERVER,
                                WEASEL_IPC_FOCUS_IN,
                                WEASEL_IPC_FOCUS_OUT,
                                WEASEL_IPC_UPDATE_INPUT_POS,
                                WEASEL_IPC_START_MAINTENANCE,
                                WEASEL_IPC_END_MAINTENANCE,
                                WEASEL_IPC_COMMIT_COMPOSITION,
                                WEASEL_IPC_CLEAR_COMPOSITION,
                                WEASEL_IPC_TRAY_COMMAND,
                                WEASEL_IPC_SELECT_CANDIDATE_ON_CURRENT_PAGE,
                                WEASEL_IPC_HIGHLIGHT_CANDIDATE_ON_CURRENT_PAGE,
                                WEASEL_IPC_CHANGE_PAGE,
                                WEASEL_IPC_RELOAD_RENDER_PREFERENCES,
                                WEASEL_IPC_LAST_COMMAND};
  constexpr std::array expected{0x8001, 0x8002, 0x8003, 0x8004, 0x8005, 0x8006,
                                0x8007, 0x8008, 0x8009, 0x800a, 0x800b, 0x800c,
                                0x800d, 0x800e, 0x800f, 0x8010, 0x8011, 0x8012};
  for (const auto [command, value] : std::views::zip(commands, expected))
    EXPECT_EQ(static_cast<int>(command), value);
}

TEST(IpcProtocol, NativeFrameBytesMatchRustGoldenValues) {
  // PipeChannel sends the native header followed by UTF-16, without a NUL.
  static_assert(sizeof(weasel::PipeMessage) == 12);
  static_assert(std::is_trivially_copyable_v<weasel::PipeMessage>);
  static_assert(std::is_standard_layout_v<weasel::PipeMessage>);
  static_assert(offsetof(weasel::PipeMessage, Msg) == 0);
  static_assert(offsetof(weasel::PipeMessage, wParam) == 4);
  static_assert(offsetof(weasel::PipeMessage, lParam) == 8);
  static_assert(sizeof(DWORD) == 4);
  static_assert(sizeof(wchar_t) == 2);
  const weasel::PipeMessage request{WEASEL_IPC_START_SESSION, 0x12345678,
                                    0x90abcdef};
  const std::array<wchar_t, 4> body{L'\u5019', 0xd83d, 0xde00, L'\n'};
  const auto request_header =
      std::bit_cast<std::array<std::uint8_t, 12>>(request);
  const auto body_bytes = std::as_bytes(std::span{body});
  std::vector<std::uint8_t> request_frame(request_header.begin(),
                                          request_header.end());
  for (const auto byte : body_bytes)
    request_frame.push_back(std::to_integer<std::uint8_t>(byte));
  const std::vector<std::uint8_t> expected_request{
      0x02, 0x80, 0,    0,    0x78, 0x56, 0x34, 0x12, 0xef, 0xcd,
      0xab, 0x90, 0x19, 0x50, 0x3d, 0xd8, 0x00, 0xde, 0x0a, 0};
  EXPECT_EQ(request_frame, expected_request);

  const auto reply_header =
      std::bit_cast<std::array<std::uint8_t, 4>>(DWORD{0x12345678});
  std::vector<std::uint8_t> reply_frame(reply_header.begin(),
                                        reply_header.end());
  for (const auto byte : body_bytes)
    reply_frame.push_back(std::to_integer<std::uint8_t>(byte));
  const std::vector<std::uint8_t> expected_reply{
      0x78, 0x56, 0x34, 0x12, 0x19, 0x50, 0x3d, 0xd8, 0, 0xde, 10, 0};
  EXPECT_EQ(reply_frame, expected_reply);
}
