#include <windows.h>
#include <WeaselIPC.h>
#include <PipeChannel.h>
#include <algorithm>
#include <chrono>
#include <cstdlib>
#include <iostream>
#include <string>
#include <vector>
int main(int argc, char** argv) {
  if (argc != 4)
    return 2;
  DWORD_PTR mask = 0, system = 0;
  if (!GetProcessAffinityMask(GetCurrentProcess(), &mask, &system))
    return 3;
  std::cout << "native_affinity=" << std::hex << mask << std::dec << '\n';
  const std::string name(argv[1]);
  const std::wstring pipe_name(name.begin(), name.end());
  const auto id = static_cast<DWORD>(std::strtoul(argv[2], nullptr, 10));
  const auto count = std::strtoul(argv[3], nullptr, 10);
  weasel::PipeChannel<weasel::PipeMessage> pipe(pipe_name);
  if (!pipe.Connect())
    return 4;
  std::vector<long long> elapsed;
  unsigned int timeouts = 0, errors = 0, late_ack = 0;
  const std::string keys = "nihaoshijieshijian ";
  for (unsigned long i = 0; i < count; ++i) {
    weasel::PipeMessage req{WEASEL_IPC_PROCESS_KEY_EVENT,
                            static_cast<DWORD>(keys[i % keys.size()]), id};
    auto start = std::chrono::steady_clock::now();
    bool accepted = false;
    try {
      const auto ack = pipe.Transact(req);
      if (ack > 1)
        ++errors;
      else
        accepted = true;
    } catch (DWORD error) {
      if (error == ERROR_TIMEOUT)
        ++timeouts;
      else
        ++errors;
    }
    const auto us = std::chrono::duration_cast<std::chrono::microseconds>(
                        std::chrono::steady_clock::now() - start)
                        .count();
    elapsed.push_back(us);
    if (accepted && us >= 500000)
      ++late_ack;
  }
  std::sort(elapsed.begin(), elapsed.end());
  auto p = [&](size_t n) {
    return elapsed[(elapsed.size() * n + 99) / 100 - 1];
  };
  std::cout << "native_key,n=" << count << ",p95_us=" << p(95)
            << ",p99_us=" << p(99) << ",max_us=" << elapsed.back()
            << ",timeouts=" << timeouts << ",errors=" << errors
            << ",late_ack_accepted=" << late_ack << '\n';
  return errors ? 1 : 0;
}