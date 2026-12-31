#include <windows.h>
#include "../test-common/ipc/legacy_protocol.h"
#include <ipc/client.h>
#include <weasel_ipc_test_client_bridge.h>
#include <algorithm>
#include <chrono>
#include <cstdlib>
#include <iostream>
#include <string>
#include <vector>

namespace {
constexpr DWORD kKeyTimeoutMs = 500;
constexpr DWORD kHandshakeTimeoutMs = 3000;
using Clock = std::chrono::steady_clock;
class Channel {
 public:
  explicit Channel(const std::wstring& name) : client_(make(name)) {}
  bool Connected() const { return client_->connected(); }
  void Disconnect() { client_->disconnect(); }
  DWORD Transact(const weasel::PipeMessage& request, DWORD timeout_ms) {
    const auto result = weasel::ipc_test_data::exchange(
        *client_, request.Msg, request.wParam, request.lParam, timeout_ms);
    if (result.error != ERROR_SUCCESS)
      throw static_cast<DWORD>(result.error);
    return result.value;
  }

 private:
  static rust::Box<weasel::ipc_test_data::MessageClient> make(
      const std::wstring& name) {
    const std::vector<std::uint16_t> units(name.begin(), name.end());
    return weasel::ipc_test_data::new_message_client(
        {units.data(), units.size()});
  }
  rust::Box<weasel::ipc_test_data::MessageClient> client_;
};

struct Measurements {
  std::vector<long long> elapsed;
  unsigned int timeouts = 0;
  unsigned int errors = 0;
  unsigned int late_ack = 0;

  void record(Clock::time_point start, bool accepted, DWORD deadline_ms) {
    const auto us = std::chrono::duration_cast<std::chrono::microseconds>(
                        Clock::now() - start)
                        .count();
    elapsed.push_back(us);
    if (accepted && us >= static_cast<long long>(deadline_ms) * 1000)
      ++late_ack;
  }

  void report(const char* label, DWORD deadline_ms) {
    std::sort(elapsed.begin(), elapsed.end());
    auto percentile = [&](size_t n) {
      return elapsed.empty() ? 0 : elapsed[(elapsed.size() * n + 99) / 100 - 1];
    };
    std::cout << label << ",n=" << elapsed.size()
              << ",p50_us=" << percentile(50) << ",p95_us=" << percentile(95)
              << ",p99_us=" << percentile(99)
              << ",max_us=" << (elapsed.empty() ? 0 : elapsed.back())
              << ",timeouts=" << timeouts << ",errors=" << errors
              << ",late_ack_accepted=" << late_ack
              << ",deadline_ms=" << deadline_ms << '\n';
  }

  void failure(DWORD error) {
    if (error == ERROR_TIMEOUT)
      ++timeouts;
    else
      ++errors;
  }
};

// One transaction covers pipe connection and a non-mutating Echo. Its
// acknowledgement proves the connection worker is running before keys enter
// the 500 ms measurement. The fixture echoes the already-created session ID.
bool handshake(Channel& pipe, DWORD id, Measurements& measurements) {
  weasel::PipeMessage req{WEASEL_IPC_ECHO, 0, id};
  const auto start = Clock::now();
  bool accepted = false;
  try {
    accepted = pipe.Transact(req, kHandshakeTimeoutMs) == id;
    if (!accepted)
      ++measurements.errors;
  } catch (DWORD error) {
    measurements.failure(error);
  }
  measurements.record(start, accepted, kHandshakeTimeoutMs);
  if (!accepted)
    pipe.Disconnect();
  return accepted;
}
}  // namespace

int main(int argc, char** argv) {
  if (argc != 4 && argc != 5)
    return 2;
  DWORD_PTR mask = 0, system = 0;
  if (!GetProcessAffinityMask(GetCurrentProcess(), &mask, &system))
    return 3;
  std::cout << "native_affinity=" << std::hex << mask << std::dec << '\n';
  const std::string name(argv[1]);
  const std::wstring pipe_name(name.begin(), name.end());
  const auto id = static_cast<DWORD>(std::strtoul(argv[2], nullptr, 10));
  const auto count = std::strtoul(argv[3], nullptr, 10);
  const auto cold_count = argc == 5 ? std::strtoul(argv[4], nullptr, 10) : 1;
  if (id == 0 || count == 0 || cold_count == 0)
    return 2;
  Channel pipe(pipe_name);
  Measurements cold, warmup, reconnect, keys;
  // Cold attempts are independent observations, including failed ones.
  // They cannot prevent the remaining cold measurements from running.
  for (unsigned long i = 0; i < cold_count; ++i) {
    pipe.Disconnect();
    handshake(pipe, id, cold);
  }
  // Establish a separate acknowledged connection for the key experiment.
  // Even if cold samples failed, continue if this warmup succeeds.
  pipe.Disconnect();
  bool complete = handshake(pipe, id, warmup);
  const std::string input = "nihaoshijieshijian ";
  for (unsigned long i = 0; complete && i < count; ++i) {
    // A failed key is counted exactly once and is never replayed. If the
    // channel disconnected, measure the next handshake outside key latency.
    if (!pipe.Connected() && !handshake(pipe, id, reconnect)) {
      complete = false;
      break;
    }
    weasel::PipeMessage req{WEASEL_IPC_PROCESS_KEY_EVENT,
                            static_cast<DWORD>(input[i % input.size()]), id};
    const auto start = Clock::now();
    bool accepted = false;
    try {
      const auto ack = pipe.Transact(req, kKeyTimeoutMs);
      if (ack > 1)
        ++keys.errors;
      else
        accepted = true;
    } catch (DWORD error) {
      keys.failure(error);
    }
    keys.record(start, accepted, kKeyTimeoutMs);
  }
  cold.report("native_cold", kHandshakeTimeoutMs);
  warmup.report("native_warmup", kHandshakeTimeoutMs);
  reconnect.report("native_reconnect", kHandshakeTimeoutMs);
  keys.report("native_key", kKeyTimeoutMs);
  std::cout << "native_result,expected=" << count
            << ",attempted=" << keys.elapsed.size()
            << ",complete=" << (complete ? "true" : "false") << '\n';
  return complete && cold.errors == 0 && keys.errors == 0 ? 0 : 1;
}
