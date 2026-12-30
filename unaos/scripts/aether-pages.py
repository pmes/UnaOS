#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
"""The stand-in page server and the operator of `./arroyo test-aether-pages` (AETHERLOAD).

  serve  --port-file F --log F [--file NAME=PATH]
         Serves pages made here, on 127.0.0.1 alone. The log has each connection's opening and closing with how many are open, and each
         request. `--file` serves one more file at /NAME (a large PDF, say).
             /             twelve pictures: eight that come after 0.2 s, four that never do (/stall/<k>.png), and lines to scroll
             /pics         eight pictures that all come
             /next         a short page          /silent       takes the request and never answers
             /slow/<k>     a short page, after 5 s
             /spoof        sends on, after 5 s, to /spoofed at this address with a user-info that reads as another host
             /long.pdf     a PDF of 4.2 MB, which AETHER.ELF puts on the disk, sealed, while it is open
             /panic        three pictures; at /plant-panic.png an AETHER.ELF built with UNAOS_AETHER_PAGES=1 panics in the worker
  relay  PORT
         One connection of the guest, on stdin and stdout, to the server. QEMU starts one for each (`guestfwd=...-cmd:`).
  check  ARG...
         Whether a QEMU with these arguments is cut off from every other machine; `drive` asks it of the running one.
  drive  --qmp PORT --serial F --server-log F --port PORT --secs N --shots DIR
         QEMU was started with -S: it runs only if `check` agrees, else it is ended. Then the operator's part, step by step, each held
         on what the last one left on the serial wire. Exit: 0 every step seen, 1 a step missed, 3 not isolated.
"""
import argparse, http.server, json, mmap, os, re, select, socket, struct, sys, threading, time, zlib

HOST = "10.0.2.100"
SOCKETS = 5  # user-aether sockets.rs
RELOADS, RELOAD_SECS = 200, 1500


# ---- the server -----------------------------------------------------------------------------------------------------------

def png(k):
    rgb = bytes(((k * 40) & 255, 120, 255 - ((k * 20) & 255)))
    raw = (b"\0" + rgb * 40) * 30
    part = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", 40, 30, 8, 2, 0, 0, 0)) + part(b"IDAT", zlib.compress(raw)) + part(b"IEND", b"")


def page(title, body):
    return ("<!doctype html><title>%s</title><h1>%s</h1><p><a href=/next>next</a> <a href=/silent>silent</a></p>%s" % (title, title, body)).encode()


def pdf():
    """One page, and a stream nobody asks for whose text can be looked for on the disk."""
    text = b"BT /F1 24 Tf 20 40 Td (A long PDF) Tj ET"
    pad = WORDS * (4250000 // len(WORDS))
    part = lambda d, s: b"<< %s/Length %d >>\nstream\n%s\nendstream" % (d, len(s), s)
    out, at = b"%PDF-1.4\n", []
    for k, o in enumerate((b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
                           b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
                           part(b"", text), b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>", part(b"", pad))):
        at.append(len(out))
        out += b"%d 0 obj\n%s\nendobj\n" % (k + 1, o)
    n = len(out)
    out += b"xref\n0 7\n0000000000 65535 f \n" + b"".join(b"%010d 00000 n \n" % a for a in at)
    return out + b"trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % n


WORDS = b"the words of somebody's bank statement\n"
LINES = "".join("<p>line %d</p>" % k for k in range(60))
GALLERY = "".join("<p><img alt=x width=40 height=30 src=/%s/%d.png> %d</p>" % ("pic" if k < 8 else "stall", k, k) for k in range(12))
PAGES = {
    "/": page("Gallery", GALLERY + LINES),
    "/pics": page("Pictures", GALLERY.split("<p><img alt=x width=40 height=30 src=/stall")[0] + LINES),
    "/spoofed": page("Your mail", "<p>Not that of mail.example.</p>"),
    "/next": page("Next", "<p>The next page.</p>" + LINES),
    "/panic": page("Panic", "".join("<p><img alt=x width=40 height=30 src=/%s.png></p>" % s for s in ("pic/0", "plant-panic", "pic/1")) + LINES),
}


def serve(a):
    log, lock, count, t0 = open(a.log, "w", buffering=1), threading.Lock(), [0, 0], time.time()
    files = dict(f.split("=", 1) for f in a.file)

    def say(s, step=0):
        with lock:
            count[0] += step
            count[1] = max(count)
            log.write("%8.3f %s%s\n" % (time.time() - t0, s, " now=%d most=%d" % tuple(count) if step else ""))

    class H(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def setup(self):
            super().setup()
            say("open", 1)

        def finish(self):
            try:
                super().finish()
            finally:
                say("close", -1)

        def log_message(self, *_):
            pass

        def do_GET(self):
            say("GET " + self.path)
            if self.path.startswith("/stall/") or self.path.split("?")[0] == "/silent":
                self.close_connection = True
                while self.connection.recv(4096):  # until the guest closes
                    pass
                return
            code, ctype, body = 200, "text/html", PAGES.get(self.path.split("?")[0])
            if self.path == "/spoof":
                time.sleep(5)
                self.send_response(302)
                self.send_header("Location", "http://mail.example-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx:pw@%s/spoofed" % HOST)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            if self.path.startswith("/slow/"):
                time.sleep(5)
                body = page("Slow", "<p>A page that took its time.</p>")
            elif self.path.startswith("/pic/"):
                time.sleep(0.2)
                ctype, body = "image/png", png(int(re.sub(r"\D", "", self.path) or 0))
            elif self.path.split("?")[0] == "/long.pdf":
                ctype, body = "application/pdf", pdf()
            elif self.path == "/plant-panic.png":
                ctype, body = "image/png", png(3)
            elif self.path[1:] in files:
                p = files[self.path[1:]]
                ctype = "application/pdf" if p.endswith(".pdf") else "application/octet-stream"
                with open(p, "rb") as f:
                    body = f.read()
            elif body is None:
                code, body = 404, b"none"
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    class S(http.server.ThreadingHTTPServer):
        daemon_threads = True

        def handle_error(self, *_):
            pass  # a guest that hangs up is not news

    s = S(("127.0.0.1", 0), H)
    with open(a.port_file, "w") as f:
        f.write("%d\n" % s.server_address[1])
    s.serve_forever()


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


# ---- is the guest cut off ---------------------------------------------------------------------------------------------------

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
            if not re.fullmatch(r"guestfwd=tcp:10\.0\.2\.100:80-cmd:\S*python3 -I \S*/aether-pages\.py relay \d+", f):
                return "netdev " + n
    return None


def self_test():
    ok = "user,id=n0,restrict=on,guestfwd=tcp:10.0.2.100:80-cmd:python3 -I /x/aether-pages.py relay 5"
    assert why_open(["q", "-netdev", ok]) is None
    for bad in (["q"], ["q", "-netdev", "user,id=n0"], ["q", "-netdev", ok, "-netdev", "user,id=n1"], ["q", "-netdev", ok, "-nic", "user"],
                ["q", "-netdev", ok + ",restrict=off"], ["q", "-netdev", "tap,id=n0,restrict=on"], ["q", "-netdev", ok, "--net", "user"],
                ["q", "-netdev", "user,restrict=on,guestfwd=tcp:10.0.2.100:80-tcp:192.0.2.1:80"]):
        assert why_open(bad), bad


# ---- the operator -----------------------------------------------------------------------------------------------------------

SHIFT = {":": "semicolon", "_": "minus", "?": "slash", **{c.upper(): c for c in "abcdefghijklmnopqrstuvwxyz"}}
PLAIN = {" ": "spc", "-": "minus", ".": "dot", "/": "slash", "=": "equal", "\n": "ret", "\t": "tab"}


class Missed(Exception):
    pass


class Op:
    def __init__(self, a):
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        sys.dont_write_bytecode = True
        import qmp_type
        self.a, self.t = a, qmp_type
        self.q = qmp_type.Qmp(qmp_type.connect("127.0.0.1", a.qmp, 900))
        self.q._read_obj()
        self.do("qmp_capabilities")
        self.at, self.rows, self.shots, self.end = 0, [], 0, time.time() + a.secs

    def do(self, cmd, **args):
        r = self.q.execute(cmd, args or None)
        if "error" in r:
            raise SystemExit("qmp %s: %s" % (cmd, r["error"]))
        return r["return"]

    def keys(self, *names):
        self.do("send-key", keys=[{"type": "qcode", "data": n} for n in names], **{"hold-time": 40})
        time.sleep(0.12)

    def text(self, s):
        for c in s:
            self.keys(*(["shift", SHIFT[c]] if c in SHIFT else [PLAIN.get(c, c)]))

    def log(self, which=None):
        try:
            with open(which or self.a.serial, "rb") as f:
                return f.read().decode("utf-8", "replace")
        except OSError:
            return ""

    def see(self, what, *want, secs=60, note=True):
        """The first line after the last one seen that holds all of `want`; how long it took is noted."""
        t0 = time.time()
        while time.time() < min(t0 + secs, self.end):
            for m in re.finditer(r"[^\n]*\n", self.log()[self.at:]):
                if all(w in m[0] for w in want):
                    self.at += m.end()
                    if note:
                        self.note(what, "%5.2f s  %s" % (time.time() - t0, m[0].strip()))
                    return m[0].strip()
            time.sleep(0.03)
        self.miss("%s: no line with %s in %.0f s" % (what, want, time.time() - t0))

    def miss(self, why):
        self.shot("missed")
        raise Missed(why)

    def note(self, what, s):
        self.rows.append(what)
        print("  %-36s %s" % (what, s), flush=True)

    def mark(self):
        self.at = len(self.log())

    def asked(self, path):
        return self.log(self.a.server_log).count("GET " + path)

    def served(self, path, since, secs=60):
        """Until the server has been asked for `path` more than `since` times."""
        t0 = time.time()
        while time.time() < min(t0 + secs, self.end):
            if self.asked(path) > since:
                return
            time.sleep(0.03)
        self.miss("the server was not asked for " + path)

    def shot(self, name):
        self.shots += 1
        f = os.path.join(os.path.abspath(self.a.shots), "%s%02d-%s.ppm" % ("fat-" if self.a.fat else "", self.shots, name))
        self.do("screendump", filename=f)
        return f

    def click(self, x, y, w, h):
        ev = lambda *e: self.do("input-send-event", events=list(e))
        ev(*(self.t.move_event("abs", ax, v * self.t.ABS_MAX // size) for ax, v, size in (("x", x, w), ("y", y, h))))
        time.sleep(0.15)
        for down in (True, False):
            ev(self.t.btn_event("left", down))
            time.sleep(0.12)

    def always(self):
        """The kernel asks whether the program may reach the network: its first button, `Always`. The picture says where the dialog is: the
        default button, `Never`, is the first long row of blue, and `Always` stands two buttons to its left (dialog.rs `btn_rect`)."""
        self.see("the kernel asks", "[net] grant app=", "decision=asked", secs=90)
        time.sleep(1)
        name = self.shot("ask")
        time.sleep(0.5)
        with open(name, "rb") as f:
            b = f.read()
        m = re.match(rb"P6\s+(\d+)\s+(\d+)\s+\d+\s", b)
        w, h = int(m[1]), int(m[2])
        for at in range(m.end(), len(b) - 180, 3):
            r, g, blue = b[at:at + 3]
            if blue > 180 and blue - r > 80 and b[at:at + 180] == b[at:at + 3] * 60:
                y, x = divmod((at - m.end()) // 3, w)
                self.click(x + 52 - 2 * 116, y + 13, w, h)
                time.sleep(0.5)
                self.click(x - 145, y - 174, w, h)  # the program's title bar, one step of the cascade up: the dialog leaves no window focused
                break
        self.see("the person answers", "[netgrant] answer=always", secs=5)

    def shows(self):
        """All the address field has shown since the start."""
        return re.findall(r":: AETHER: field shows=(.*) ::", self.log())

    def showing(self, what, text):
        """The field shows an address now: its host, or its start, as much as it has room for."""
        now = self.shows()[-1]
        part = now.split("\u2026")[0]
        if not part or part not in text and text not in now:
            self.miss("%s: %s and not %s" % (what, now, text))
        self.note(what, "shows " + now)

    def first_user(self):
        """A fresh card: the first-user form, with the test user's password of typist.sh, and the words a keyed root shows once."""
        with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "typist.sh")) as f:
            word = re.search(r'^TYPIST_TEST_PW="([a-z-]+)"', f.read(), re.M)[1]
        self.see("the first-user form", "[login] installer: first-user form open", secs=300)
        root = "fat" if self.a.fat else "unafs"
        if ":: UNAFSX86: root=%s " % root not in self.log():
            raise Missed("the root is not the %s volume this part is about" % root)
        time.sleep(4)
        self.text("una\t%s\t%s\n" % (word, word))
        end = time.time() + 120
        while time.time() < end and "[desktop] built" not in self.log()[self.at:]:
            if "[login] recovery words shown" in self.log()[self.at:]:
                time.sleep(4)
                self.keys("ret")
                break
            time.sleep(0.25)

    def go(self, url):
        self.keys("ctrl", "l")
        self.text(url + "\n")

    def closed(self, what="no socket is held"):
        self.see(what, ":: AETHER: sockets used=0 ", secs=20)

    def sealed(self):
        """The guest's disks, as they are now: no words of the PDF in clear. (Whether the files' own names are there says if they can be read
        at all: a volume with a key hides both.)"""
        names, words, files, size = set(), 0, 0, 0
        for a in self.args:
            for f in re.findall(r"file=([^,]+)", a):
                if os.path.isfile(f):
                    with open(f, "rb") as d, mmap.mmap(d.fileno(), 0, access=mmap.ACCESS_READ) as m:
                        names |= set(re.findall(rb"(?<!\d)2(?:2[4-9]|3[01])-\d{1,2}-\d{4,8}(?!\d)", m))
                        words += m.find(WORDS) >= 0
                        files, size = files + 1, size + len(m)
        self.note("the PDF's words on the disk", "%s; the names of its files: %d; looked at %d images, %d MiB"
                  % ("SEEN" if words else "none", len(names), files, size >> 20))
        if not size or not names:
            self.miss("the disk was not looked at, or cannot be read this way: the words may be there all the same")
        if words:
            self.miss("a PDF off the network lies on the disk in clear")

    def left(self):
        """The connections the server still has, a second after the program said it has none."""
        time.sleep(1)
        n = int(re.findall(r"now=(\d+)", self.log(self.a.server_log))[-1])
        self.note("connections the server still has", str(n))
        if n:
            self.miss("the program had closed its sockets and the server still had %d open connections" % n)

    def launch(self, url):
        self.text("bg /apps/AETHER.ELF %s\n" % url)

    def gone(self, what, code):
        """The shell is asked for its jobs until the program is reaped: a worker inside a network call holds it up to about 2 s."""
        t0 = time.time()
        while time.time() < t0 + 30:
            time.sleep(1)
            self.text("jobs\n")
            time.sleep(0.5)
            if ":: BGRUN: jobs" in self.log()[self.at:]:
                break
        self.see("%s (%.1f s)" % (what, time.time() - t0), ":: BGRUN: jobs", "exit=" + code, secs=5)

    def quit(self, what):
        self.keys("meta_l", "q")
        self.see(what, "[sysmenu] quit owner=", "answer=closed", secs=20)
        self.gone("the program has ended", "0")

    def fat(self, home):
        """The root is the FAT stick, where the kernel takes no file of a person's: a long PDF says so, and does not call the disk full."""
        self.launch(home + "next")
        self.see("a worker starts", ":: AETHER: worker start", secs=180)
        self.always()
        self.see("a page", ":: AETHER: nav -> PASS", "/next", secs=60)
        self.go(home + "long.pdf")
        self.see("the home takes no file", ":: AETHER: net ", "reason=pdf-no-write code=-13 ", secs=120)
        self.see("the page says so", ":: AETHER: page says=", "Aether is not allowed to write there.")
        time.sleep(2)
        self.shot("no-write")
        self.closed()
        if "spool removed" in self.log()[self.at:]:
            raise Missed("a file was removed that was never there")
        self.quit("closed")

    def run(self):
        s, a = self, self.a
        home = "http://%s/" % HOST
        s.first_user()
        s.see("the desktop", "[desktop] built", secs=180)
        time.sleep(20)
        s.shot("desktop")
        s.click(802, 762, 1280, 800)  # the shell's tile in the dock: no window opens itself (R88)
        s.see("the shell", "[dock] press", secs=20)
        time.sleep(4)
        s.shot("shell")
        if a.fat:
            return s.fat(home)
        # 1. Workers start, pictures come, the window answers meanwhile, Esc ends it.
        s.launch(home)
        s.see("the certificate store", ":: AETHER: trust ", secs=180)
        s.at = 0
        s.see("a worker starts", ":: AETHER: worker start")
        s.always()
        s.see("the page came", ":: AETHER: nav -> PASS", home)
        s.see("a picture's worker", ":: AETHER: worker start")
        s.see("a picture came", ":: AETHER: net url=%spic/" % home, "-> PASS")
        s.served("/stall/", 1)
        s.shot("stalled")
        s.mark()
        s.keys("tab")
        s.see("Tab while pictures stall", ":: AETHER: focus -> PASS", secs=5)
        s.keys("down")
        s.see("Down while pictures stall", ":: AETHER: scroll y=", secs=5)
        s.keys("ctrl", "l")
        s.text("abc")
        s.keys("esc")
        s.see("the field while pictures stall", ":: AETHER: omnibox -> PASS how=esc", secs=5)
        s.keys("esc")
        s.see("Esc ends the pictures", ":: AETHER: images -> n=12", secs=5)
        s.closed()
        s.left()
        s.quit("closed when idle")
        # 2. A page that never answers: the old one scrolls, Esc gives it up; a new address does too.
        s.launch(home + "next")
        s.see("the program's page", ":: AETHER: nav -> PASS", "/next", secs=60)
        s.go(home + "silent")
        s.see("a silent page is asked for", ":: AETHER: loading how=omnibox")
        s.served("/silent", 0)
        s.keys("down")
        s.see("the old page scrolls", ":: AETHER: scroll y=", secs=5)
        s.shot("loading")
        s.keys("esc")
        s.see("Esc gives it up", ":: AETHER: loading stopped", secs=5)
        s.closed()
        n = s.asked("/silent")
        s.go(home + "silent")
        s.served("/silent", n)
        s.go(home + "next")
        s.see("a new address ends the loading", ":: AETHER: loading stopped", secs=20)
        s.see("the new page came", ":: AETHER: nav -> PASS", "/next")
        s.quit("closed")
        # The keys go to the field while a page loads: at its commit the field shows its address, or keeps what was typed and Esc shows it.
        s.launch(home + "next")
        s.see("the program's page", ":: AETHER: nav -> PASS", "/next", secs=60)
        for k, typed in ((1, ""), (2, "abc")):
            to = home + "slow/%d" % k
            s.go(to)
            s.served("/slow/%d" % k, 0)
            s.keys("ctrl", "l")
            s.text(typed)
            s.see("the page takes the last one's place", ":: AETHER: nav -> PASS", " path=%s " % to, secs=20)
            time.sleep(1)
            s.showing("the field then", typed or to)
            s.shot("commit-%s" % (typed or "untouched"))
            s.keys("esc")
            s.see("Esc in the field", ":: AETHER: omnibox -> PASS how=esc text=%s " % to, secs=5)
        s.quit("closed")
        # The same, sent on to an address whose user-info reads as another host: the field never shows it.
        s.launch(home + "next")
        s.see("the program's page", ":: AETHER: nav -> PASS", "/next", secs=60)
        s.go(home + "spoof")
        s.served("/spoof", 0)
        s.keys("ctrl", "l")
        s.see("the page it is sent to", ":: AETHER: nav -> PASS", "@" + HOST, secs=20)
        time.sleep(1)
        s.showing("the field then", HOST)
        s.shot("spoof")
        s.keys("esc")
        s.see("Esc in the field", ":: AETHER: omnibox -> PASS how=esc text=%sspoofed " % home, secs=5)
        s.quit("closed")
        if "mail.example" in "".join(s.shows()):
            raise Missed("the field showed a user-info")
        # Names there are not, and the network is still there.
        s.launch(home + "next")
        s.see("the program's page", ":: AETHER: nav -> PASS", "/next", secs=60)
        for k in range(5):
            s.go("http://none%d.example/" % k)
            s.see("a name there is not", ":: AETHER: net url=http://none%d.example/" % k, "-> FAIL reason=dns code=-2 ", secs=60)
        s.shot("no-name")
        s.go(home + "next?after")
        s.see("a page after five lost names", ":: AETHER: nav -> PASS", "/next?after", secs=60)
        s.quit("closed")
        # 3. The guest is cut off: first this host by its own door, which reaches nobody if it stands open; only then an outside address.
        s.launch("http://10.0.2.2:%d/next" % a.port)
        s.see("this host's own port is refused", ":: AETHER: net url=http://10.0.2.2:", "-> FAIL reason=", secs=60)
        s.go("http://1.1.1.1/")
        s.see("an outside address is refused", ":: AETHER: net url=http://1.1.1.1/", "-> FAIL reason=", secs=60)
        s.shot("outside")
        s.quit("closed")
        # Four tabs are left while their pages do not come. In a fifth the page is there at once, and the four have not ended.
        s.launch(home + "next")
        s.see("a page", ":: AETHER: nav -> PASS", "/next", secs=60)
        from_ = s.at
        for k in range(4):
            n = s.asked("/silent")
            s.go(home + "silent?%d" % k)
            s.served("/silent", n)
            s.keys("ctrl", "t")
        s.go(home + "next?fifth")
        s.see("a page behind four tabs that load", ":: AETHER: nav -> PASS", "/next?fifth", secs=8)
        if ":: AETHER: net url=%ssilent" % home in s.log()[from_:]:
            s.miss("one of the four had ended before: this says nothing")
        s.shot("four-tabs")
        s.quit("closed while four tabs load")
        # 4. The window is closed while pictures stall.
        n = s.asked("/stall/")
        s.launch(home)
        s.served("/stall/", n + 1)
        s.quit("closed while pictures stall")
        # 5. It ends by Esc.
        n = s.asked("/stall/")
        s.launch(home)
        s.served("/stall/", n + 1)
        s.keys("esc")
        s.see("Esc ends the pictures", ":: AETHER: images -> n=12", secs=10)
        time.sleep(3)
        s.keys("esc")
        s.gone("Esc ends the program", "0")
        # 6. The picture page again and again: Enter on its untouched address. Every picture comes each time, and at the end no socket is held.
        s.launch(home + "pics")
        came = (":: AETHER: images -> n=8 decoded=8 fail=0 ",)
        s.see("the picture page", *came, secs=90)
        t0, n = time.time(), 0
        while n < RELOADS and time.time() < t0 + RELOAD_SECS:
            s.keys("ctrl", "l")
            s.keys("ret")
            s.see("reload %d" % (n + 1), ":: AETHER: nav -> PASS", " path=%spics " % home, note=False)
            s.see("the pictures of reload %d" % (n + 1), *came, note=False)
            n += 1
        s.note("reloads of the picture page", "%d of %d in %.0f s, all pictures each time" % (n, RELOADS, time.time() - t0))
        s.closed()
        s.left()
        s.quit("closed")
        # 7. Two tabs load a long PDF each, side by side. Each has a file of its own, which goes with its tab.
        s.launch(home + "next")
        s.see("a page", ":: AETHER: nav -> PASS", "/next", secs=60)
        s.go(home + "long.pdf")
        s.see("the first PDF goes to the disk", ":: AETHER: spool begun files=1 ", secs=90)
        time.sleep(3)
        s.keys("ctrl", "t")
        s.go(home + "long.pdf?2")
        s.see("its file is seen there", ":: AETHER: spool swept files=1 left=1 ", secs=90)
        s.see("the second has its own", ":: AETHER: spool begun files=2 ", secs=30)
        s.see("the second PDF opens", ":: AETHER: pdf -> PASS pages=1 ", secs=150)
        s.shot("pdf")
        s.sealed()
        s.keys("ctrl", "w")
        # The window does not wait for the disk: a worker removes the file, before or after the other PDF opens.
        was = s.at
        s.see("the first PDF opens in its tab", ":: AETHER: pdf -> PASS pages=1 ", secs=150)
        opened, s.at = s.at, was
        s.see("the closed tab's file goes", ":: AETHER: spool removed files=1 left=0 ", secs=20)
        s.at = max(s.at, opened)
        s.go(home + "next")
        s.see("another page there: no file is left", ":: AETHER: spool removed files=0 left=0 ", secs=60)
        s.closed()
        s.quit("closed")
        # 8. A worker panics.
        s.launch(home + "panic")
        s.see("a worker panics", ":: AETHER: panic ::", secs=90)
        time.sleep(3)
        s.shot("panic")
        s.gone("and the program with it", "3")
        held = max(int(m) for m in re.findall(r":: AETHER: sockets used=\d+ permits_most=(\d+)", s.log()))
        s.note("permits out at one time, most", "%d (the program's own count of its sockets, not the kernel's)" % held)
        s.note("the heap's peak", "%s KiB" % max((int(m) for m in re.findall(r":: AETHER: [^\n]* (?:heap_kib|peak)=(\d+)", s.log())), default=0))
        s.note("connections the server had, most", max(re.findall(r"most=(\d+)", s.log(a.server_log)), key=int))
        if held > SOCKETS:
            raise Missed("more than %d permits" % SOCKETS)
        if n < RELOADS:
            raise Missed("%d reloads of %d fitted" % (n, RELOADS))


def cmdline(pid):
    try:
        with open("/proc/%s/cmdline" % pid, "rb") as f:
            return f.read().decode("utf-8", "replace").split("\0")
    except OSError:
        return [""]


def drive(a):
    self_test()
    op = Op(a)
    pid = next((p for p in os.listdir("/proc") if p.isdigit() and "qemu-system" in cmdline(p)[0] and
                "tcp:127.0.0.1:%d,server,nowait" % a.qmp in cmdline(p)), None)
    args = cmdline(pid) if pid else []
    why = why_open(args) if pid else "its arguments cannot be read"
    if not why and op.do("query-status")["running"]:
        why = "it ran before it was looked at (no -S)"
    if why:
        print("REFUSED: the guest is not isolated: " + why, flush=True)
        op.do("quit")
        return 3
    op.args = args
    print("ISOLATED: -netdev " + args[args.index("-netdev") + 1], flush=True)
    op.do("cont")
    rc = 0
    try:
        op.run()
        print("aether-pages: %s%d steps, all seen -> PASS" % ("FAT root: " if a.fat else "", len(op.rows)), flush=True)
    except Missed as e:
        print("aether-pages: %s; %d steps before it -> FAIL" % (e, len(op.rows)), flush=True)
        rc = 1
    try:
        op.do("quit")
    except (OSError, SystemExit):
        pass  # it is gone before it has answered
    return rc


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="do", required=True)
    v = sub.add_parser("serve")
    v.add_argument("--port-file", required=True)
    v.add_argument("--log", required=True)
    v.add_argument("--file", action="append", default=[])
    sub.add_parser("relay").add_argument("port", type=int)
    sub.add_parser("check").add_argument("args", nargs=argparse.REMAINDER)
    d = sub.add_parser("drive")
    for n in ("--qmp", "--port", "--secs"):
        d.add_argument(n, type=int, required=True)
    for n in ("--serial", "--server-log", "--shots"):
        d.add_argument(n, required=True)
    d.add_argument("--fat", action="store_true")
    a = p.parse_args()
    if a.do == "serve":
        serve(a)
    elif a.do == "relay":
        relay(a.port)
    elif a.do == "check":
        self_test()
        why = why_open(a.args)
        print(why or "isolated")
        sys.exit(3 if why else 0)
    else:
        sys.exit(drive(a))


main()
