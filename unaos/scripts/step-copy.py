#!/usr/bin/env python3
"""step-copy.py <log or -> <from>:<to>... — shows the text of one step of `./arroyo` as it comes (BUILDWATCH, `_step_run`).

The step writes its stdout and stderr into files of the run's folder, never to this program, so nothing that happens here can reach the
step. <from> is such a file, open for reading, <to> is where that stream went before there was a record. A <log> gets a copy of all.

How far it has come is kept in the open file itself, by moving its position after each piece is delivered. arroyo holds the same open
file: if this program is killed, arroyo goes on from that position when the step has ended. A piece is at most 4096 bytes, which a pipe
takes whole or not at all; killed between the piece and the move, that one piece is shown twice.

It ends when arroyo sends USR1 (the step has ended), after it has delivered all there is. If arroyo itself is gone, it goes on as long as
a process has the files open for writing. A log that cannot be written is given up. `--try` does nothing: can this run here at all?
"""
import fcntl
import os
import select
import signal
import sys

PIECE = 4096


def put(fd, data):
    while data:
        try:
            data = data[os.write(fd, data):]
        except BlockingIOError:
            select.select([], [fd], [])


def orphaned(parent, files):
    """arroyo is gone, and nobody can write these files any more: a read lease is given only then."""
    if os.getppid() == parent:
        return False
    for fd in files:
        try:
            fcntl.fcntl(fd, fcntl.F_SETLEASE, fcntl.F_RDLCK)
            fcntl.fcntl(fd, fcntl.F_SETLEASE, fcntl.F_UNLCK)
        except BlockingIOError:
            return False
        except (OSError, AttributeError):
            pass  # no leases here: the end of arroyo is the end
    return True


def main():
    parent = os.getppid()
    wake, waker = os.pipe()
    os.set_blocking(waker, False)
    signal.set_wakeup_fd(waker, warn_on_full_buffer=False)
    signal.signal(signal.SIGIO, signal.SIG_IGN)
    signal.signal(signal.SIGUSR1, lambda *_: None)
    try:
        log = os.open(sys.argv[1], os.O_WRONLY | os.O_APPEND)
    except OSError:
        log = None
    ways = [tuple(map(int, w.split(":"))) for w in sys.argv[2:]]
    at = {f: os.lseek(f, 0, os.SEEK_CUR) for f, _ in ways}

    def deliver():
        nonlocal log
        for f, to in ways:
            if os.fstat(f).st_size < at[f]:
                at[f] = 0  # the step emptied its own output
            while data := os.pread(f, PIECE, at[f]):
                put(to, data)
                at[f] += len(data)
                os.lseek(f, at[f], os.SEEK_SET)
                if log is not None:
                    try:
                        put(log, data)
                    except OSError:
                        log = None

    last = False
    while True:
        deliver()
        if last:
            return
        last = bool(select.select([wake], [], [], 0.05)[0]) or orphaned(parent, at)


if sys.argv[1:] != ["--try"]:
    try:
        main()
    except OSError:
        sys.exit(1)
