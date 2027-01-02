# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
"""Finds the dump Windows wrote of a crashed process, and reads where it crashed."""
import os
import pathlib
import struct
import time

FOLDER = pathlib.Path(os.environ["LOCALAPPDATA"]) / "CrashDumps"
THREADS, MODULES, EXCEPTION = 3, 4, 6
STACK_BYTES, CALLERS = 16384, 12


def find(pid, seconds=15):
    """The dump of the process, once it is completely written."""
    end, size = time.monotonic() + seconds, -1
    while time.monotonic() < end:
        path = next(FOLDER.glob(f"*.{pid}.dmp"), None)
        if path:
            now = path.stat().st_size
            if now and now == size:
                return path
            size = now
        time.sleep(0.5)
    return None


def describe(path):
    """The exception, the place, and what on the stack looks like the calls that led there."""
    with open(path, "rb") as dump:
        def read(offset, form):
            dump.seek(offset)
            return struct.unpack(form, dump.read(struct.calcsize(form)))

        count, directory = read(8, "<II")
        streams = {kind: start for kind, _, start in (read(directory + 12 * i, "<III") for i in range(count))}
        modules = []
        for i in range(read(streams[MODULES], "<I")[0]):
            base, size, _, _, name = read(streams[MODULES] + 4 + 108 * i, "<QIIII")
            length = read(name, "<I")[0]
            text = read(name + 4, f"<{length}s")[0].decode("utf-16-le")
            modules.append((base, size, text.rsplit("\\", 1)[-1]))

        def place(address):
            return next((f"{name}+{address - base:x}" for base, size, name in modules if base <= address < base + size),
                        None)

        thread, code, where = read(streams[EXCEPTION], "<I4xI12xQ")
        callers = []
        for i in range(read(streams[THREADS], "<I")[0]):
            ident, start, size, data = read(streams[THREADS] + 4 + 48 * i, "<I20xQII")
            if ident == thread:
                _, context = read(streams[EXCEPTION] + 160, "<II")
                skip = max(read(context + 0x98, "<Q")[0] - start, 0)  # Rsp
                words = max(min(size - skip, STACK_BYTES), 0) // 8
                callers = [p for p in map(place, read(data + skip, f"<{words}Q")) if p][:CALLERS]
        return {"code": f"0x{code:08x}", "at": place(where) or f"0x{where:x}", "stack": callers}
