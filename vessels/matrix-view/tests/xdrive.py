# SPDX-License-Identifier: LGPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
"""A person at an X display (BROWSER-CARD-WINDOW, LEDGER SR1829), for tests/window.rs: reads one order a line, answers one line.

move X Y | key KEYSYM (or Control_L+KEYSYM) | click | wheel NOTCHES (down: more than 0) | shot FILE   ("shot" writes the whole screen as a binary PPM)
focus | blur   (the window under the pointer has the keyboard; no window has it)
Xlib and XTest through ctypes; exit 3 when this machine has neither."""
import ctypes as c
import ctypes.util
import sys


def lib(name):
    p = ctypes.util.find_library(name)
    if not p:
        print("no lib" + name, flush=True)
        sys.exit(3)
    return c.CDLL(p)


x, t = lib("X11"), lib("Xtst")
x.XOpenDisplay.restype = c.c_void_p
x.XDefaultRootWindow.argtypes = [c.c_void_p]
x.XDefaultRootWindow.restype = c.c_ulong
x.XSync.argtypes = [c.c_void_p, c.c_int]
x.XStringToKeysym.restype = c.c_ulong
x.XKeysymToKeycode.argtypes = [c.c_void_p, c.c_ulong]
x.XSetInputFocus.argtypes = [c.c_void_p, c.c_ulong, c.c_int, c.c_ulong]
x.XDisplayWidth.argtypes = x.XDisplayHeight.argtypes = [c.c_void_p, c.c_int]


class Image(c.Structure):
    _fields_ = [("width", c.c_int), ("height", c.c_int), ("xoffset", c.c_int), ("format", c.c_int), ("data", c.POINTER(c.c_ubyte)),
                ("byte_order", c.c_int), ("unit", c.c_int), ("bit_order", c.c_int), ("pad", c.c_int), ("depth", c.c_int),
                ("line", c.c_int), ("bpp", c.c_int)]


x.XGetImage.argtypes = [c.c_void_p, c.c_ulong, c.c_int, c.c_int, c.c_uint, c.c_uint, c.c_ulong, c.c_int]
x.XGetImage.restype = c.POINTER(Image)
for f in (t.XTestFakeMotionEvent, t.XTestFakeKeyEvent, t.XTestFakeButtonEvent):
    f.argtypes = [c.c_void_p, c.c_int, c.c_int, c.c_int, c.c_ulong] if f is t.XTestFakeMotionEvent else [c.c_void_p, c.c_uint, c.c_int, c.c_ulong]
d = x.XOpenDisplay(None)
if not d:
    print("no display", flush=True)
    sys.exit(3)
root, w, h = x.XDefaultRootWindow(d), x.XDisplayWidth(d, 0), x.XDisplayHeight(d, 0)
print("ready", flush=True)
for order in sys.stdin:
    a = order.split()
    if a[0] == "move":
        t.XTestFakeMotionEvent(d, -1, int(a[1]), int(a[2]), 0)
    elif a[0] == "click":
        for down in (1, 0):
            t.XTestFakeButtonEvent(d, 1, down, 0)
    elif a[0] == "wheel":
        for _ in range(abs(int(a[1]))):
            for down in (1, 0):
                t.XTestFakeButtonEvent(d, 5 if int(a[1]) > 0 else 4, down, 0)
    elif a[0] in ("focus", "blur"):
        x.XSetInputFocus(d, 1 if a[0] == "focus" else 0, 1, 0)  # PointerRoot, None
    elif a[0] == "key":
        codes = [x.XKeysymToKeycode(d, x.XStringToKeysym(k.encode())) for k in a[1].split("+")]
        x.XSetInputFocus(d, 1, 1, 0)  # PointerRoot: there is no window manager to give the window the keyboard
        for code in codes:
            t.XTestFakeKeyEvent(d, code, 1, 0)
        for code in reversed(codes):
            t.XTestFakeKeyEvent(d, code, 0, 0)
    elif a[0] == "shot":
        i = x.XGetImage(d, root, 0, 0, w, h, 0xFFFFFFFF, 2).contents
        raw = c.string_at(i.data, i.line * i.height)
        rgb = bytearray(w * h * 3)
        for k in range(3):  # 32 bits a pixel, blue first
            rgb[k::3] = raw[2 - k::4]
        with open(a[1], "wb") as f:
            f.write(b"P6 %d %d 255\n" % (w, h) + rgb)
    x.XSync(d, 0)
    print("ok", flush=True)
