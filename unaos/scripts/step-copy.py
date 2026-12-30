#!/usr/bin/env python3
"""step-copy.py <log or -> <0 or 1> <from>:<to>... — shows the text of one step of `./arroyo` as it comes (BUILDWATCH, `_step_run`).

Only for a step whose output goes to a pipe. The step writes into files of the run's folder, never to this program, so nothing that
happens here can hurt it. <from> is such a file, open for reading, <to> is the pipe the stream went to before there was a record. A
<log> gets a copy of all; one that cannot be written is given up.

How far it has come is kept in the open file itself, by moving its position after each piece is delivered. arroyo holds the same open
file: if this program is killed, arroyo goes on from that position when the step has ended. A piece is at most 4096 bytes, which a pipe
takes whole or not at all; killed between the piece and the move, that one piece is shown twice.

The step has ended when arroyo sends USR1. All there is is delivered, and arroyo goes on. If a process still has the files open for
writing (the step left it behind, or arroyo was killed), a copy of this program goes on until there is none.

A reader that has gone away ends the step, as it would without a record: `stop_step`. `--try` does nothing: can this run here at all?
"""
import ctypes
import fcntl
import os
import select
import signal
import subprocess
import sys
import time

PIECE = 4096
AHEAD = 64 << 20  # arroyo has reserved as much before the step began
KEEP_SIZE, PUNCH = 1, 2


def put(fd, data):
    while data:
        try:
            data = data[os.write(fd, data):]
        except BlockingIOError:
            select.select([], [fd], [])


def written_to(files):
    """Has anybody one of these files open for writing? A read lease is given only when nobody has."""
    for fd in files:
        try:
            fcntl.fcntl(fd, fcntl.F_SETLEASE, fcntl.F_RDLCK)
            fcntl.fcntl(fd, fcntl.F_SETLEASE, fcntl.F_UNLCK)
        except BlockingIOError:
            return True
        except (OSError, AttributeError):
            pass  # no leases here: it cannot be known, and nobody is waited for
    return False


def stop_step(parent, in_shell, step_ended):
    """The reader is gone. The first thing the step writes would end it with SIGPIPE; it writes to a file, so it is told.

    Only processes below arroyo: its process group is the caller's too. arroyo itself only for a step that is one of its own functions
    (`in_shell`): there it is arroyo that would have written. What ignores PIPE (a Rust program does) gets TERM a second
    later. Where the caller has PIPE ignored, everything it starts goes on without a reader, and so does the step."""
    try:
        with open(f"/proc/{parent}/status") as f:
            ignored = next(int(line.split()[1], 16) for line in f if line.startswith("SigIgn"))
        if ignored >> (signal.SIGPIPE - 1) & 1:
            return
    except (OSError, StopIteration):
        pass
    begun = time.monotonic()
    below = {parent} if in_shell else set()
    while time.monotonic() - begun < 10:
        table = subprocess.run(["ps", "-eo", "pid=,ppid="], capture_output=True, text=True).stdout
        new = below | {parent}
        up = [tuple(map(int, line.split())) for line in table.splitlines()]
        alive = {p for p, _ in up}
        below &= alive
        if parent not in alive and not below:
            return
        while new:
            new = {p for p, q in up if q in new and p != os.getpid()} - below
            below |= new
        for p in below:
            try:
                os.kill(p, signal.SIGPIPE if time.monotonic() - begun < 1 else signal.SIGTERM)
            except OSError:
                pass
        if step_ended(0.05):
            return


class Room:
    """Keeps room reserved ahead of what the step has written, so that a disk that fills meanwhile does not fail its next line."""

    def __init__(self, fd):
        self.fd, self.to, self.holed = fd, AHEAD, 0

    def call(self, mode, at, length):
        try:
            fd = os.open(f"/proc/self/fd/{self.fd}", os.O_RDWR)
        except OSError:
            return False
        try:
            f = ctypes.CDLL(None, use_errno=True).fallocate
            f.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_int64, ctypes.c_int64]
            return f(fd, mode, at, length) == 0
        except AttributeError:
            return False
        finally:
            os.close(fd)

    def keep(self, size, delivered):
        if size + AHEAD // 2 < self.to:
            return
        more = size + AHEAD - self.to
        if not self.call(KEEP_SIZE, self.to, more):
            # The disk is full. The log's own beginning, delivered already, makes room for what comes.
            until = delivered // PIECE * PIECE
            if until > self.holed and self.call(KEEP_SIZE | PUNCH, self.holed, until - self.holed):
                more = min(more, until - self.holed)
                self.holed = until
            if not self.call(KEEP_SIZE, self.to, more):
                return
        self.to += more

    def give_back(self):
        try:
            fd = os.open(f"/proc/self/fd/{self.fd}", os.O_RDWR)
            os.ftruncate(fd, os.fstat(fd).st_size)
            os.close(fd)
        except OSError:
            pass


def main():
    parent = os.getppid()
    try:
        os.setsid()  # a KILL to the whole group ends the step, and its last lines are still shown
    except OSError:
        pass
    wake, waker = os.pipe()
    os.set_blocking(waker, False)
    signal.set_wakeup_fd(waker, warn_on_full_buffer=False)
    signal.signal(signal.SIGIO, signal.SIG_IGN)
    signal.signal(signal.SIGUSR1, lambda *_: None)
    try:
        log = os.open(sys.argv[1], os.O_WRONLY | os.O_APPEND)
    except OSError:
        log = None
    ways = [tuple(map(int, w.split(":"))) for w in sys.argv[3:]]
    at = {f: os.lseek(f, 0, os.SEEK_CUR) for f, _ in ways}
    room = {f: Room(f) for f, _ in ways}

    def step_ended(wait):
        return bool(select.select([wake], [], [], wait)[0])

    def deliver():
        nonlocal log
        any_text, more = False, True
        while more:
            more = False
            for f, to in ways:  # a piece of each in turn
                size = os.fstat(f).st_size
                if size < at[f]:
                    at[f] = 0  # the step emptied its own output
                data = os.pread(f, PIECE, at[f])
                if not data:
                    continue
                try:
                    put(to, data)
                except BrokenPipeError:
                    stop_step(parent, sys.argv[2] == "1", step_ended)
                    raise
                at[f] += len(data)
                os.lseek(f, at[f], os.SEEK_SET)
                room[f].keep(size, at[f])
                if log is not None:
                    try:
                        put(log, data)
                    except OSError:
                        log = None
                any_text = more = True
        return any_text

    ended, wait = False, 0.01
    while True:
        wait = 0.01 if deliver() else min(wait * 1.5, 0.05)
        if ended:
            if not written_to(at):
                break
            if os.getppid() == parent and os.fork():
                os._exit(0)  # arroyo goes on; the copy stays with what the step left behind
            parent = 0
            time.sleep(wait)
        elif os.getppid() != parent:
            ended = True
        else:
            ended = step_ended(wait)
    for r in room.values():
        r.give_back()


if sys.argv[1:] != ["--try"]:
    try:
        main()
    except OSError:
        sys.exit(1)
