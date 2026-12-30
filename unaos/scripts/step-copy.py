#!/usr/bin/env python3
"""step-copy.py <log> — the copier of one stream of one step of `./arroyo` (BUILDWATCH, `_step_run`).

stdin is the step's stdout or stderr, stdout is where that stream went before there was a record. Every byte goes to the log and
on to its place as soon as it is there: nothing is held back, changed or put in another order. A reader that is slow is waited for.

It ends when the stream ends. A process the step left behind may hold the stream open: arroyo sends USR1 when the step's command has
ended, and then the copier waits one second more, passes on what is in the pipe by then, and ends.

A log that cannot be opened or written is given up and the step goes on. A place that cannot be written ends the copier, so the command meets a
closed pipe, as it would without one. `--try` does nothing: arroyo asks with it whether this can run here at all.
"""
import array
import fcntl
import os
import select
import signal
import sys
import termios
import time

LEFT_BEHIND = 1.0


def put(fd, data):
    while data:
        try:
            data = data[os.write(fd, data):]
        except BlockingIOError:
            select.select([], [fd], [])


def main():
    wake, waker = os.pipe()
    os.set_blocking(waker, False)
    signal.set_wakeup_fd(waker, warn_on_full_buffer=False)
    signal.signal(signal.SIGUSR1, lambda *_: None)
    try:
        log = os.open(sys.argv[1], os.O_WRONLY | os.O_APPEND)
    except OSError:
        log = None

    def copy(most):
        nonlocal log
        data = os.read(0, most)
        if data and log is not None:
            try:
                put(log, data)
            except OSError:
                log = None
        put(1, data)
        return len(data)

    until = None
    while until is None or time.monotonic() < until:
        wait = None if until is None else max(0.0, until - time.monotonic())
        ready = select.select([0] if until else [0, wake], [], [], wait)[0]
        if wake in ready:
            until = time.monotonic() + LEFT_BEHIND
        if 0 in ready and not copy(65536):
            return
    # What the command wrote is in the pipe; what comes later is from the process it left behind.
    held = array.array("i", [0])
    fcntl.ioctl(0, termios.FIONREAD, held)
    left = held[0]
    while left > 0:
        n = copy(min(left, 65536))
        if not n:
            return
        left -= n


if sys.argv[1:] != ["--try"]:
    try:
        main()
    except OSError:
        sys.exit(1)
