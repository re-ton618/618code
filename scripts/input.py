#!/usr/bin/env python3
"""A mouse and a keyboard for a compositor without them (scripts/headless.sh).

Speaks wlr-virtual-pointer and virtual-keyboard to $WAYLAND_DISPLAY and stays
plugged in, as a seat has a device only while there is one. The keyboard is a
US one, whole: a key with Shift is what it is on a desk, which the keymaps
wtype makes up are not. Each line read is a command: `move X Y`,
`down [right]`, `up [right]`, `wheel LINES`, `key ctrl+shift+t`,
`hold ctrl+shift+t MS`, `type TEXT`, `sleep MS`. X and Y are points of an output as large as the arguments say.
"""

import array
import os
import socket
import struct
import subprocess
import sys
import tempfile
import time

WIDTH, HEIGHT = int(sys.argv[1]), int(sys.argv[2])
# In the order they are first used, as the protocol wants them numbered.
REGISTRY, CALLBACK, SEAT, POINTERS, KEYBOARDS, POINTER, KEYBOARD = range(2, 9)
LEFT, RIGHT = 0x110, 0x111

# What the kernel calls the keys, and the bit of each modifier.
KEYS = {"escape": 1, "backspace": 14, "tab": 15, "enter": 28, "space": 57}
KEYS |= {"up": 103, "left": 105, "right": 106, "down": 108, "delete": 111}
KEYS |= {"home": 102, "end": 107, "pageup": 104, "pagedown": 109}
ROWS = ((2, "1234567890-="), (16, "qwertyuiop[]"), (30, "asdfghjkl;'`"))
for first, row in (*ROWS, (43, "\\zxcvbnm,./")):
    KEYS |= {key: first + at for at, key in enumerate(row)}
MODIFIERS = {"shift": (42, 1), "ctrl": (29, 4), "alt": (56, 8), "super": (125, 64)}
SHIFTED = dict(zip('!@#$%^&*()_+{}:"~|<>?', "1234567890-=[];'`\\,./"))


def text(value):
    raw = value.encode() + b"\0"
    return struct.pack("=I", len(raw)) + raw + b"\0" * (-len(raw) % 4)


wire = socket.socket(socket.AF_UNIX)
wire.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], os.environ["WAYLAND_DISPLAY"]))


def send(target, opcode, body=b""):
    wire.sendall(struct.pack("=II", target, (len(body) + 8) << 16 | opcode) + body)


def exactly(count):
    data = b""
    while len(data) < count:
        more = wire.recv(count - len(data))
        if not more:
            sys.exit("the compositor is gone")
        data += more
    return data


# The registry's names, until the sync after it is answered.
send(1, 1, struct.pack("=I", REGISTRY))
send(1, 0, struct.pack("=I", CALLBACK))
names = {}
while True:
    target, head = struct.unpack("=II", exactly(8))
    body = exactly((head >> 16) - 8)
    if target == CALLBACK:
        break
    if target == REGISTRY and head & 0xFFFF == 0:
        name, length = struct.unpack("=II", body[:8])
        names[body[8 : 7 + length].decode()] = name

bound = (
    ("wl_seat", SEAT),
    ("zwlr_virtual_pointer_manager_v1", POINTERS),
    ("zwp_virtual_keyboard_manager_v1", KEYBOARDS),
)
for interface, target in bound:
    body = struct.pack("=I", names[interface]) + text(interface)
    send(REGISTRY, 0, body + struct.pack("=II", 1, target))
send(POINTERS, 0, struct.pack("=II", SEAT, POINTER))
send(KEYBOARDS, 0, struct.pack("=II", SEAT, KEYBOARD))

compile_us = ["xkbcli", "compile-keymap", "--layout", "us"]
keymap = subprocess.run(compile_us, capture_output=True, check=True).stdout + b"\0"
with tempfile.TemporaryFile() as file:
    file.write(keymap)
    file.flush()
    message = struct.pack("=IIII", KEYBOARD, 16 << 16, 1, len(keymap))
    passed = array.array("i", [file.fileno()])
    wire.sendmsg([message], [(socket.SOL_SOCKET, socket.SCM_RIGHTS, passed)])


def press(key, held=(), seconds=0.01):
    mask = 0
    for name in held:
        code, bit = MODIFIERS[name]
        mask |= bit
        send(KEYBOARD, 1, struct.pack("=III", now(), code, 1))
        send(KEYBOARD, 2, struct.pack("=IIII", mask, 0, 0, 0))
    for down in (1, 0):
        send(KEYBOARD, 1, struct.pack("=III", now(), KEYS[key], down))
        time.sleep(seconds if down else 0.01)
    for name in reversed(held):
        code, bit = MODIFIERS[name]
        mask &= ~bit
        send(KEYBOARD, 1, struct.pack("=III", now(), code, 0))
        send(KEYBOARD, 2, struct.pack("=IIII", mask, 0, 0, 0))


def now():
    return int(time.monotonic() * 1000) & 0xFFFFFFFF


for line in iter(sys.stdin.readline, ""):
    command, *rest = line.split() or [""]
    if command in ("key", "hold"):
        *held, key = rest[0].split("+")
        press(key or "=", held, *(int(ms) / 1000 for ms in rest[1:]))
        continue
    if command == "type":
        for letter in line.rstrip("\n").partition(" ")[2]:
            key = SHIFTED.get(letter, "space" if letter == " " else letter.lower())
            press(key, ["shift"] if letter in SHIFTED or letter.isupper() else [])
        continue
    if command == "move":
        x, y = int(rest[0]), int(rest[1])
        send(POINTER, 1, struct.pack("=IIIII", now(), x, y, WIDTH, HEIGHT))
    elif command in ("down", "up"):
        button = RIGHT if rest == ["right"] else LEFT
        send(POINTER, 2, struct.pack("=III", now(), button, int(command == "down")))
    elif command == "wheel":
        lines = int(rest[0])
        send(POINTER, 5, struct.pack("=I", 0))
        send(POINTER, 7, struct.pack("=IIii", now(), 0, lines * 15 * 256, lines))
    elif command == "sleep":
        time.sleep(int(rest[0]) / 1000)
        continue
    send(POINTER, 4)
    time.sleep(0.02)
