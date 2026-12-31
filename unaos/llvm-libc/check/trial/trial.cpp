/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* The C++ half of the trial: called on threads which Rust's std started. Its
 * exceptions go through Rust's unwinder, the only one in the program. */
#include <atomic>
#include <cstdio>
#include <memory>
#include <mutex>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>

static std::mutex lock;
static std::vector<std::string> names{"made before main"};
static std::atomic<int> unwound;

struct PerThread {
  int id = 0;
  ~PerThread() { std::printf("C++: the thread of call %d ends\n", id); }
};
static thread_local PerThread per_thread;

struct Guard {
  std::string text = "a text too long to be in the string itself";
  ~Guard() { ++unwound; }
};

[[gnu::noinline]] static int deep(int depth) {
  Guard guard;
  if (depth == 0)
    throw std::runtime_error("thrown in C++");
  return deep(depth - 1) + static_cast<int>(guard.text.size());
}

/* 0, or the number of what went wrong. */
extern "C" int cxx_work(int id) noexcept {
  if (per_thread.id != 0)
    return 1;
  per_thread.id = id;

  int caught = 0;
  for (int i = 0; i < 100; ++i) {
    try {
      deep(5);
    } catch (const std::logic_error &) {
      return 2;
    } catch (const std::exception &error) {
      caught += std::string(error.what()) == "thrown in C++";
    }
  }
  if (caught != 100)
    return 3;

  {
    std::lock_guard hold(lock);
    if (names.empty() || names.front() != "made before main")
      return 4;
    names.push_back(std::to_string(id));
  }

  auto number = std::make_unique<int>(0);
  std::thread([&] { *number = id * 2; }).join();
  return *number == id * 2 && per_thread.id == id ? 0 : 5;
}

extern "C" int cxx_calls() noexcept {
  std::lock_guard hold(lock);
  return unwound == 600 * static_cast<int>(names.size() - 1)
             ? static_cast<int>(names.size() - 1)
             : -1;
}
