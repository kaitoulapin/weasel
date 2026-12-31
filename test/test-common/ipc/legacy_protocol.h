#pragma once

#include <cstddef>
#include <windows.h>

// Historical C++ pipe layout, used solely as an independent wire oracle.
// Production command IDs, framing and transport live in weasel-ipc (Rust).
inline constexpr std::size_t legacy_ipc_buffer_size = 4 * 1024;
inline constexpr std::size_t legacy_ipc_buffer_length =
    legacy_ipc_buffer_size / sizeof(WCHAR);

enum WEASEL_IPC_COMMAND {
  WEASEL_IPC_ECHO = (WM_APP + 1),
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
  WEASEL_IPC_LAST_COMMAND
};

namespace weasel {
struct PipeMessage {
  WEASEL_IPC_COMMAND Msg;
  DWORD wParam;
  DWORD lParam;
};
}  // namespace weasel
