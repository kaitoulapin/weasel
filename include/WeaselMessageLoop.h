#pragma once

namespace weasel {

// Run the calling thread's message queue until WM_QUIT, preserving its exit
// code. The caller owns the windows and any workers that feed the queue.
int RunMessageLoop();

}  // namespace weasel
