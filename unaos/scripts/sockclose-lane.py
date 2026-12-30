#!/usr/bin/env python3
"""SOCKCLOSE (LEDGER SR10742): the host side of `./arroyo test-sockclose` and `test-sockclose-arm`, whose guest reaches no other machine.

serve  a server on 127.0.0.1: answers "hi?\\n" with "yes\\n", counts "bye\\n", then waits for the other end to hang up
relay  one guest connection (QEMU's guestfwd runs it): stdin/stdout to the server and back
check  -- the arguments of a QEMU: "isolated", or why not (exit 3)
drive  looks at the running QEMU, lets it go, types the first-user form and the test's name (--at-boot: the boot runs it, nothing
       is typed), waits for its line, judges it and the wire
judge  a capture alone: every connection the guest opened to the server, and how the guest ended it
"""
import argparse, os, re, select, socket, struct, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
SERVER = bytes((10, 0, 2, 100))
LINE = ":: SOCKCLOSE: "


def serve(a):
    log, lock, count = open(a.log, "w", buffering=1), threading.Lock(), [0, 0, 0, 0]

    def say(what, step):
        with lock:
            count[0] += step
            count[1] = max(count[0], count[1])
            count[2] += step > 0
            count[3] += what == "bye"
            log.write("%s now=%d most=%d served=%d byes=%d\n" % (what, *count))

    def one(c):
        say("open", 1)
        try:
            while True:
                b = c.recv(4096)
                if not b:
                    break
                if b.endswith(b"?\n"):
                    c.sendall(b"yes\n")
                if b.endswith(b"bye\n"):
                    say("bye", 0)
        except OSError:
            pass
        c.close()
        say("close", -1)

    s = socket.create_server(("127.0.0.1", 0), backlog=128)
    with open(a.port_file, "w") as f:
        f.write("%d\n" % s.getsockname()[1])
    while True:
        threading.Thread(target=one, args=(s.accept()[0],), daemon=True).start()


def relay(port):
    s = socket.create_connection(("127.0.0.1", port))
    ways = {0: s.fileno(), s.fileno(): 1}
    while True:
        for fd in select.select(list(ways), [], [])[0]:
            try:
                b = os.read(fd, 65536)
                if not b:
                    return
                while b:
                    b = b[os.write(ways[fd], b):]
            except OSError:
                return


def why_open(args):
    """None when QEMU's arguments leave the guest no way to another machine; else the reason."""
    nets = [args[i + 1] if i + 1 < len(args) else "" for i, a in enumerate(args) if a in ("-netdev", "--netdev")]
    for a in args:
        if re.fullmatch(r"--?(nic|net|readconfig)", a) or re.match(r"(vfio|usb-host)", a):
            return a + " is given"
    if not nets:
        return "no -netdev is given: QEMU makes an open one"
    for n in nets:
        o = n.split(",")
        if o[0] != "user" or "restrict=on" not in o or any(re.match(r"restrict|hostfwd|smb", x) and x != "restrict=on" for x in o):
            return "netdev " + n
        for f in (x for x in o if x.startswith("guestfwd")):
            if not re.fullmatch(r"guestfwd=tcp:10\.0\.2\.100:80-cmd:\S*python3 -I \S*/sockclose-lane\.py relay \d+", f):
                return "netdev " + n
    return None


def cmdline(pid):
    try:
        with open("/proc/%s/cmdline" % pid, "rb") as f:
            return f.read().decode("utf-8", "replace").split("\0")
    except OSError:
        return [""]


def wire(path):
    """{guest port: set of what was seen} for the guest's connections to the server, off a little-endian pcap."""
    seen = {}
    with open(path, "rb") as f:
        b = f.read()
    at = 24
    while at + 16 <= len(b):
        n = struct.unpack_from("<I", b, at + 8)[0]
        p = b[at + 16:at + 16 + n]
        at += 16 + n
        if len(p) < 54 or p[12:14] != b"\x08\x00" or p[23] != 6:
            continue
        t = 14 + (p[14] & 15) * 4
        if len(p) < t + 14:
            continue
        sport, dport = struct.unpack_from(">HH", p, t)
        out = p[30:34] == SERVER
        if not out and p[26:30] != SERVER:
            continue
        s = seen.setdefault(sport if out else dport, set())
        for bit, name in ((1, "fin"), (2, "syn"), (4, "rst")):
            if p[t + 13] & bit:
                s.add(("guest " if out else "server ") + name)
    return seen


def judge(path):
    c = {p: s for p, s in wire(path).items() if "guest syn" in s}
    fin = sum("guest fin" in s for s in c.values())
    rst = sum("guest rst" in s and "guest fin" not in s for s in c.values())
    silent = sorted(p for p, s in c.items() if not s & {"guest fin", "guest rst"})
    print("WIRE: guest_connections=%d ended_by_fin=%d ended_by_reset=%d never_ended=%d%s" % (
        len(c), fin, rst, len(silent), " ports=%s" % silent if silent else ""), flush=True)
    return bool(c) and not silent and rst > 0


def drive(a):
    sys.dont_write_bytecode = True
    sys.path.insert(0, HERE)
    import qmp_type as q
    qmp = q.Qmp(q.connect("127.0.0.1", a.qmp, 60))
    qmp._read_obj()
    qmp.execute("qmp_capabilities")
    pid = next((p for p in os.listdir("/proc") if p.isdigit() and "qemu-system" in cmdline(p)[0] and
                "tcp:127.0.0.1:%d,server,nowait" % a.qmp in cmdline(p)), None)
    args = cmdline(pid) if pid else []
    why = why_open(args) if pid else "its arguments cannot be read"
    if not why and qmp.execute("query-status")["return"]["running"]:
        why = "it ran before it was looked at (no -S)"
    if why:
        print("REFUSED: the guest is not isolated: " + why, flush=True)
        qmp.execute("quit")
        return 3
    print("ISOLATED: -netdev " + args[args.index("-netdev") + 1], flush=True)
    qmp.execute("cont")
    end = time.time() + a.secs

    def log():
        with open(a.serial, "rb") as f:
            return f.read().decode("utf-8", "replace")

    def see(*texts):
        while time.time() < end:
            s = log()
            for t in texts:
                if t in s:
                    print("seen: " + t, flush=True)
                    return t
            time.sleep(0.5)
        print("NOT SEEN in %d s: %s" % (a.secs, " | ".join(texts)), flush=True)
        return None

    def keys(codes):
        time.sleep(4)
        for k in codes:
            qmp.execute("send-key", {"keys": [{"type": "qcode", "data": k}]})
            time.sleep(0.12)

    with open(os.path.join(HERE, "typist.sh")) as f:
        word = [q.qcode(c) for c in re.search(r'^TYPIST_TEST_PW="([a-z-]+)"', f.read(), re.M)[1]]
    typed = not a.at_boot
    ok = bool(see("[login] installer: first-user form open" if typed else LINE))
    if ok and typed:
        keys([q.qcode(c) for c in "una"] + ["tab"] + word + ["tab"] + word + ["ret"])
        if see("[login] recovery words shown", "[desktop] built") == "[login] recovery words shown":
            keys(["ret"])
        ok = bool(see("[desktop] built"))
    if ok and typed:
        time.sleep(30)  # the start-up self-tests of the process model end first: they count programs and handles too
        w, h = map(int, re.search(r"\[display\] gop (\d+)x(\d+)", log()).groups())
        at = [q.move_event("abs", ax, v * q.ABS_MAX // size) for ax, v, size in (("x", 802, 1280), ("y", 762, 800))]
        for ev in (at, [q.btn_event("left", True)], [q.btn_event("left", False)]):  # the shell's tile in the dock (R88)
            qmp.execute("input-send-event", {"events": ev})
            time.sleep(0.15)
        print("panel %dx%d (the tile is known for 1280x800)" % (w, h), flush=True)
        ok = bool(see("[dock] press"))
    if ok and typed:
        keys([q.qcode(c) for c in "tests sockclose"] + ["ret"])
        ok = bool(see(LINE))
    if not ok:
        qmp.execute("screendump", {"filename": a.pcap + ".ppm"})
    time.sleep(3)
    try:
        qmp.execute("quit")
    except (OSError, SystemExit):
        pass  # it is gone before it has answered
    time.sleep(1)
    for l in log().splitlines():
        if LINE in l or "panicked" in l:
            print("SERIAL: " + l, flush=True)
            ok = ok and "panicked" not in l and (LINE not in l or "-> PASS ::" in l)
    with open(a.server_log) as f:
        last = (f.read().splitlines() or ["nothing"])[-1]
    print("SERVER: last line: " + last, flush=True)
    byes = re.search(r"byes=(\d+)", last)
    rounds = re.search(re.escape(LINE) + r".* want=(\d+) ", log())  # every round but the first says its last words and closes at once
    ok = judge(a.pcap) and ok and " now=0 " in last and bool(byes and rounds) and int(byes[1]) == int(rounds[1]) - 1
    print("sockclose-lane: -> " + ("PASS" if ok else "FAIL"), flush=True)
    return 0 if ok else 1


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="do", required=True)
    v = sub.add_parser("serve")
    v.add_argument("--port-file", required=True)
    v.add_argument("--log", required=True)
    sub.add_parser("relay").add_argument("port", type=int)
    sub.add_parser("check").add_argument("args", nargs=argparse.REMAINDER)
    sub.add_parser("judge").add_argument("pcap")
    d = sub.add_parser("drive")
    d.add_argument("--at-boot", action="store_true")
    d.add_argument("--qmp", type=int, required=True)
    d.add_argument("--secs", type=int, required=True)
    for n in ("--serial", "--server-log", "--pcap"):
        d.add_argument(n, required=True)
    a = p.parse_args()
    if a.do == "serve":
        serve(a)
    elif a.do == "relay":
        relay(a.port)
    elif a.do == "check":
        why = why_open(a.args)
        print(why or "isolated")
        sys.exit(3 if why else 0)
    elif a.do == "judge":
        sys.exit(0 if judge(a.pcap) else 1)
    else:
        sys.exit(drive(a))


if __name__ == "__main__":
    main()
