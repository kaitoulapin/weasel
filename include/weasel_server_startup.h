#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

enum class weasel_startup_next : std::uint32_t {
  exit,
  run,
  run_with_update,
  open_user_directory,
  open_install_directory,
  failed,
};

struct weasel_server_instance;

weasel_startup_next weasel_server_startup(const wchar_t* command_line,
                                          std::size_t len,
                                          std::uint32_t ascii_enable,
                                          std::uint32_t ascii_disable);
weasel_server_instance* weasel_server_instance_acquire(std::uint32_t* error);
void weasel_server_instance_free(weasel_server_instance*);
}
