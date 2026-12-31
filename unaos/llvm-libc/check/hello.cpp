/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* One C++ program on LLVM's libc++ and C library, for the first boot. As
 * hello.c: a PASS or FAIL line for each thing, and the exit code is the number
 * of FAIL lines. NOT RUN is neither: see place.h.
 *
 *   hello-cxx.ELF [a file it may write and remove; else a new one in the home]
 *
 * It makes and removes a folder beside that file, with ".d" behind its name.
 */
#include "place.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <future>
#include <iomanip>
#include <iostream>
#include <map>
#include <memory>
#include <mutex>
#include <new>
#include <random>
#include <regex>
#include <shared_mutex>
#include <sstream>
#include <stdexcept>
#include <string>
#include <thread>
#include <typeinfo>
#include <vector>

static int failed, not_run;

template <typename Try> static void check(const char *name, Try right) {
  try {
    if (right()) {
      std::cout << "PASS  " << name << '\n';
      return;
    }
    std::cout << "FAIL  " << name << '\n';
  } catch (const std::exception &error) {
    std::cout << "FAIL  " << name << " (thrown: " << error.what() << ")\n";
  }
  ++failed;
}

static std::vector<std::string> *order;
struct Constructed {
  std::string text = "before main";
  Constructed() { order = new std::vector<std::string>{text}; }
  // libc++ writes std::cout out after this.
  ~Constructed() { std::cout << "PASS  a static destructor"; }
};
static Constructed constructed;

static std::atomic<int> destroyed;
struct PerThread {
  int value = 41;
  ~PerThread() { ++destroyed; }
};
static thread_local PerThread per_thread;

struct Base {
  virtual ~Base() = default;
  virtual int number() const { return 1; }
};
struct Derived : Base {
  int number() const override { return 2; }
};

struct Guard {
  int &count;
  ~Guard() { ++count; }
};
[[gnu::noinline]] static void thrower(int depth, int &count) {
  Guard guard{count};
  if (depth == 0)
    throw std::runtime_error("thrown");
  thrower(depth - 1, count);
}

static bool strings_and_vectors() {
  std::vector<std::string> words;
  for (int i = 0; i < 1000; ++i)
    words.push_back("a word too long for the string itself, " +
                    std::to_string(999 - i));
  std::sort(words.begin(), words.end());
  std::map<std::string, int> places;
  for (const std::string &word : words)
    places.emplace(word, static_cast<int>(places.size()));
  return words.front().ends_with(", 0") && words.back().ends_with(", 999") &&
         places.size() == 1000 && places[words[500]] == 500;
}

static bool new_and_delete() {
  struct alignas(256) Aligned {
    char bytes[256];
  };
  auto aligned = std::make_unique<Aligned[]>(3);
  std::unique_ptr<Base> object = std::make_unique<Derived>();
  volatile std::size_t much = SIZE_MAX / 4;
  bool refused = false;
  try {
    ::operator delete(
        ::operator new(much)); // `new char[much]` may be left out.
  } catch (const std::bad_alloc &) {
    refused = true;
  }
  return reinterpret_cast<std::uintptr_t>(aligned.get()) % 256 == 0 &&
         object->number() == 2 && refused;
}

static bool exceptions() {
  int count = 0;
  try {
    thrower(10, count);
  } catch (const std::logic_error &) {
    return false;
  } catch (const std::exception &error) {
    return count == 11 && std::string(error.what()) == "thrown";
  }
  return false;
}

static bool type_information() {
  std::unique_ptr<Base> base = std::make_unique<Base>();
  std::unique_ptr<Base> derived = std::make_unique<Derived>();
  const Base &object = *derived;
  return dynamic_cast<Derived *>(derived.get()) != nullptr &&
         dynamic_cast<Derived *>(base.get()) == nullptr &&
         typeid(object) == typeid(Derived);
}

static bool threads() {
  std::mutex lock;
  long sum = 0;
  std::vector<std::thread> threads;
  for (int i = 0; i < 4; ++i)
    threads.emplace_back([&, i] {
      per_thread.value += i;
      for (int k = 0; k < 10000; ++k) {
        std::lock_guard hold(lock);
        ++sum;
      }
    });
  for (std::thread &thread : threads)
    thread.join();
  return sum == 40000 && destroyed == 4 && per_thread.value == 41;
}

static bool condition_variable() {
  std::mutex lock;
  std::condition_variable changed;
  int turn = 0;
  std::thread other([&] {
    std::unique_lock hold(lock);
    for (int i = 0; i < 100; ++i) {
      changed.wait(hold, [&] { return turn % 2 == 1; });
      ++turn;
      changed.notify_one();
    }
  });
  {
    std::unique_lock hold(lock);
    for (int i = 0; i < 100; ++i) {
      changed.wait(hold, [&] { return turn % 2 == 0; });
      ++turn;
      changed.notify_one();
    }
  }
  other.join();
  std::unique_lock hold(lock);
  return turn == 200 && changed.wait_for(hold, std::chrono::milliseconds(10)) ==
                            std::cv_status::timeout;
}

// The machine may not know the time of day: these must end all the same.
static bool timed_waits() {
  using namespace std::chrono;
  std::mutex lock;
  std::condition_variable never;
  std::unique_lock hold(lock);
  const auto start = steady_clock::now();
  return never.wait_until(hold, start + milliseconds(10)) ==
             std::cv_status::timeout &&
         !never.wait_until(hold, system_clock::now() + milliseconds(10),
                           [] { return false; }) &&
         steady_clock::now() - start < seconds(5);
}

static bool exception_from_a_thread() {
  std::future<int> result = std::async(std::launch::async, []() -> int {
    int count = 0;
    thrower(3, count);
    return count;
  });
  try {
    static_cast<void>(result.get());
  } catch (const std::runtime_error &error) {
    return std::string(error.what()) == "thrown";
  }
  return false;
}

static bool once_and_shared() {
  std::once_flag once;
  std::shared_mutex lock;
  std::atomic<int> times{0};
  std::vector<std::thread> threads;
  for (int i = 0; i < 4; ++i)
    threads.emplace_back([&] {
      std::shared_lock hold(lock);
      std::call_once(once, [&] { ++times; });
    });
  for (std::thread &thread : threads)
    thread.join();
  return times == 1;
}

static bool streams() {
  std::ostringstream out;
  out << std::setw(5) << -42 << '|' << std::hex << std::showbase << 255 << '|'
      << std::fixed << std::setprecision(3) << 3.14159265;
  std::istringstream in("17 0.5 word");
  int whole = 0;
  double part = 0;
  std::string word;
  in >> whole >> part >> word;
  return out.str() == "  -42|0xff|3.142" && whole == 17 && part == 0.5 &&
         word == "word";
}

static bool wide() {
  std::wostringstream out;
  out << L"\u20ac" << 7;
  return out.str() == L"\u20ac7" && std::to_wstring(1.5) == L"1.500000";
}

static bool regular_expression() {
  std::smatch match;
  const std::string text = "lld: error: 12 lines";
  return std::regex_search(text, match, std::regex("error: ([0-9]+)")) &&
         match[1] == "12";
}

static bool clocks() {
  const auto before = std::chrono::steady_clock::now();
  std::this_thread::sleep_for(std::chrono::milliseconds(20));
  return std::chrono::steady_clock::now() - before >=
         std::chrono::milliseconds(20);
}

static bool time_of_day() {
  return std::chrono::system_clock::now().time_since_epoch().count() > 0;
}

static bool random_numbers() {
  std::random_device device;
  const auto first = device();
  // Not the same number eight times.
  for (int i = 0; i < 8; ++i)
    if (device() != first)
      return true;
  return false;
}

static bool file(const char *path) {
  {
    std::ofstream out(path);
    out << "written by C++, " << 42 << '\n';
    if (!out.flush())
      return false;
  }
  std::string line;
  std::ifstream in(path);
  const bool read = std::getline(in, line) && line == "written by C++, 42";
  in.close();
  return std::remove(path) == 0 && read && !std::ifstream(path);
}

// What libc++ asks the C library for in <filesystem>. remove_all goes through
// openat and unlinkat, space through statvfs.
static bool folders(const std::string &name) {
  namespace fs = std::filesystem;
  const fs::path folder = fs::absolute(name + ".d");
  fs::create_directories(folder / "a" / "b");
  std::ofstream(folder / "a" / "one") << "one";
  std::ofstream(folder / "a" / "b" / "two") << "two and more";
  // Over a file which is there: it gets the length and the mode of the other.
  fs::copy_file(folder / "a" / "one", folder / "a" / "b" / "two",
                fs::copy_options::overwrite_existing);
  // About 2020. Not from now(): the machine may think it is 1970.
  const fs::file_time_type time(std::chrono::hours(24 * 365 * 50));
  fs::last_write_time(folder / "a" / "one", time);
  int entries = 0;
  for (const auto &entry : fs::recursive_directory_iterator(folder))
    entries += entry.exists();
  return entries == 4 && fs::file_size(folder / "a" / "b" / "two") == 3 &&
         fs::canonical(folder / "a" / ".." / "a") == folder / "a" &&
         time - fs::last_write_time(folder / "a" / "one") <=
             std::chrono::seconds(2);
}

static bool folders_removed(const std::string &name) {
  namespace fs = std::filesystem;
  return fs::remove_all(name + ".d") == 5 && !fs::exists(name + ".d");
}

static bool space() {
  const auto space = std::filesystem::space(".");
  return space.capacity > 0 && space.available <= space.capacity;
}

template <typename Try>
static void check_file(const char *name, Try right, const char *path) {
  if (path != nullptr) {
    check(name, [=] { return right(path); });
    return;
  }
  std::cout << "NOT RUN  " << name << ": " << NO_PLACE << '\n';
  ++not_run;
}

int main(int argc, char **argv) {
  const char *path = argc > 1 ? argv[1] : place("hello-cxx", ".d");
  std::cout << "hello: C++ on UnaOS\n";
  check("a static constructor",
        [] { return order != nullptr && order->front() == constructed.text; });
  check("string, vector, sort, map", strings_and_vectors);
  check("new and delete", new_and_delete);
  check("an exception, thrown and caught", exceptions);
  check("dynamic_cast and typeid", type_information);
  check("thread, mutex, thread_local with a destructor", threads);
  check("condition_variable", condition_variable);
  check("timed waits on both clocks", timed_waits);
  check("future, and an exception from a thread", exception_from_a_thread);
  check("call_once and shared_mutex", once_and_shared);
  check("string streams", streams);
  check("wide characters", wide);
  check("regex", regular_expression);
  check("the steady clock and a sleep", clocks);
  check("system_clock", time_of_day);
  check("random_device", random_numbers);
  check_file("a file, written, read and removed", file, path);
  check_file("folders and files by std::filesystem", folders, path);
  check("std::filesystem::space", space);
  check_file("std::filesystem::remove_all", folders_removed, path);
  std::cout << "hello: " << failed << " FAIL, " << not_run << " NOT RUN\n";
  return failed;
}
