# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
"""Starts the game in its normal window without letting it take the focus or the mouse.

The Windows functions it would do that with are changed in the memory of that one process: while another window is
active they do nothing. Click the game, and it works as usual. The game is always started with -insecure.
"""
import ctypes
import struct
import threading
import time
from ctypes import wintypes as w

kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
user32 = ctypes.WinDLL("user32", use_last_error=True)
win32u = ctypes.WinDLL("win32u")
ntdll = ctypes.WinDLL("ntdll")
P, N = ctypes.c_void_p, ctypes.c_size_t


def declare(function, result, *arguments):
    function.restype, function.argtypes = result, arguments
    return function


class StartupInfo(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("a", P), ("desktop", P), ("title", P), ("rect", w.DWORD * 7), ("flags", w.DWORD),
                ("show", w.WORD), ("b", w.WORD), ("c", P), ("handles", P * 3)]


class ProcessInfo(ctypes.Structure):
    _fields_ = [("process", P), ("thread", P), ("pid", w.DWORD), ("tid", w.DWORD)]


class CopyData(ctypes.Structure):
    _fields_ = [("kind", N), ("size", w.DWORD), ("text", ctypes.c_char_p)]


create = declare(kernel32.CreateProcessW, w.BOOL, w.LPCWSTR, w.LPWSTR, P, P, w.BOOL, w.DWORD, P, w.LPCWSTR, P, P)
read_memory = declare(kernel32.ReadProcessMemory, w.BOOL, P, P, P, N, P)
write_memory = declare(kernel32.WriteProcessMemory, w.BOOL, P, P, P, N, P)
allocate = declare(kernel32.VirtualAllocEx, P, P, P, N, w.DWORD, w.DWORD)
protect = declare(kernel32.VirtualProtectEx, w.BOOL, P, P, N, w.DWORD, P)
remote_thread = declare(kernel32.CreateRemoteThread, P, P, P, N, P, P, w.DWORD, P)
terminate = declare(kernel32.TerminateProcess, w.BOOL, P, w.UINT)
resume = declare(kernel32.ResumeThread, w.DWORD, P)
close_handle = declare(kernel32.CloseHandle, w.BOOL, P)
wait_for = declare(kernel32.WaitForSingleObject, w.DWORD, P, w.DWORD)
exit_code = declare(kernel32.GetExitCodeProcess, w.BOOL, P, P)
create_job = declare(kernel32.CreateJobObjectW, P, P, w.LPCWSTR)
set_job = declare(kernel32.SetInformationJobObject, w.BOOL, P, ctypes.c_int, P, w.DWORD)
assign_job = declare(kernel32.AssignProcessToJobObject, w.BOOL, P, P)
each_window = ctypes.WINFUNCTYPE(w.BOOL, P, P)
enumerate_windows = declare(user32.EnumWindows, w.BOOL, each_window, P)
send_message = declare(user32.SendMessageTimeoutW, N, P, w.UINT, P, P, w.UINT, w.UINT, P)
class_name = declare(user32.GetClassNameW, ctypes.c_int, P, w.LPWSTR, ctypes.c_int)
foreground = declare(user32.GetForegroundWindow, P)
window_process = declare(user32.GetWindowThreadProcessId, w.DWORD, P, P)
suspend_all = declare(ntdll.NtSuspendProcess, ctypes.c_long, P)
resume_all = declare(ntdll.NtResumeProcess, ctypes.c_long, P)

NO, YES = bytes.fromhex("31C0C3"), bytes.fromhex("B801000000C3")  # return 0; return 1
# What each does while the game is not the active window. What runs past the end goes on as the original.
RULES = {
    "NtUserSetForegroundWindow": YES,
    "NtUserSetActiveWindow": NO,
    "NtUserClipCursor": YES,
    "NtUserSetCursorPos": YES,
    "NtUserSetCapture": NO,
    "NtUserSetCursor": bytes.fromhex("4885C9 7503 31C0C3"),  # not hidden
    "NtUserSetWindowPos": bytes.fromhex("834C243810"),  # with SWP_NOACTIVATE
    # SW_SHOWNORMAL, SW_SHOW, SW_RESTORE and SW_SHOWDEFAULT become SW_SHOWNOACTIVATE
    "NtUserShowWindow": bytes.fromhex("83FA01740F 83FA05740A 83FA097405 83FA0A7505 BA04000000"),
}
# mov r10, rcx; mov eax, <number>; test ...; jne; syscall; ret; int 2E; ret: 24 bytes that work at any address
SYSCALL = bytes.fromhex("4C8BD1B8"), bytes.fromhex("0F05")


def address(function):
    return ctypes.cast(function, P).value


def check(ok):
    if not ok:
        raise ctypes.WinError(ctypes.get_last_error())
    return ok


def patch(process, pid):
    """False while the process has not loaded the two libraries yet (they are at the same place in all)."""
    two = ctypes.create_string_buffer(2)
    for library in (user32, win32u):
        if not read_memory(process, library._handle, two, 2, None) or two.raw != b"MZ":
            return False
    suspend_all(process)
    try:
        memory = check(allocate(process, None, 4096, 0x3000, 0x40))
        for name, rule in RULES.items():
            function = address(getattr(win32u, name))
            original = ctypes.create_string_buffer(24)
            check(read_memory(process, function, original, 24, None))
            if original.raw[:4] != SYSCALL[0] or original.raw[18:20] != SYSCALL[1]:
                raise RuntimeError(f"{name} is not as expected")
            code = (bytes.fromhex("51 52 4150 4151 4883EC38 48B8") + struct.pack("<Q", address(foreground))
                    + bytes.fromhex("FFD0 4889C1 488D542430 C744243000000000 48B8")
                    + struct.pack("<Q", address(window_process))
                    + bytes.fromhex("FFD0 8B442430 4883C438 4159 4158 5A 59 3D") + struct.pack("<I", pid)
                    + bytes([0x74, len(rule)]) + rule + original.raw)
            jump = bytes.fromhex("FF2500000000") + struct.pack("<Q", memory)
            old = w.DWORD()
            check(write_memory(process, memory, code, len(code), None))
            if not protect(process, function, len(jump), 0x40, ctypes.byref(old)):
                if name == next(iter(RULES)):  # still being loaded: nothing is changed yet
                    return False
                raise ctypes.WinError(ctypes.get_last_error())
            check(write_memory(process, function, jump, len(jump), None))
            check(protect(process, function, len(jump), old.value, ctypes.byref(old)))
            memory += (len(code) + 15) & ~15
        return True
    finally:
        resume_all(process)


def job():
    """What is in it ends with this runner, however that ends."""
    handle = check(create_job(None, None))
    limits = ctypes.create_string_buffer(144)  # JOBOBJECT_EXTENDED_LIMIT_INFORMATION
    struct.pack_into("<I", limits, 16, 0x2000)  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    check(set_job(handle, 9, limits, len(limits)))
    return handle


class Game:
    def __init__(self, exe, folder, arguments):
        info, process = StartupInfo(flags=1, show=4), ProcessInfo()  # STARTF_USESHOWWINDOW, SW_SHOWNOACTIVATE
        info.cb = ctypes.sizeof(info)
        self.job = job()
        line = ctypes.create_unicode_buffer(f'"{exe}" {arguments}')
        check(create(str(exe), line, None, None, False, 4, None, str(folder), ctypes.byref(info),
                     ctypes.byref(process)))  # CREATE_SUSPENDED
        self.process, self.pid = process.process, process.pid
        self.samples = self.active = 0
        try:
            check(assign_job(self.job, self.process))
            resume(process.thread)
            end = time.monotonic() + 5
            while not patch(self.process, self.pid):
                if time.monotonic() > end:
                    raise RuntimeError("the game did not load user32")
                time.sleep(0.001)
        except BaseException:
            self.stop()
            raise
        finally:
            close_handle(process.thread)
        threading.Thread(target=self.watch, daemon=True).start()

    def watch(self):
        """How often it was the active window after all: because it was clicked, or the patches missed something."""
        while self.exited() is None:
            pid = w.DWORD()
            window_process(foreground(), ctypes.byref(pid))
            self.samples += 1
            self.active += pid.value == self.pid
            time.sleep(0.05)

    def exited(self, seconds=0):
        """The exit code, or None while it runs."""
        if not self.process or wait_for(self.process, int(seconds * 1000)):
            return None
        code = w.DWORD()
        check(exit_code(self.process, ctypes.byref(code)))
        return code.value

    def crash(self):
        """Makes the game read what is not there, to see whether a crash is noticed."""
        check(remote_thread(self.process, None, 0, 0x10, None, 0, None))

    def command(self, text):
        """Runs a console command, also one that Lua may not run. The engine takes it as a window message."""
        data = CopyData(0, len(text) + 1, text.encode())

        def send(window, _):
            pid, name = w.DWORD(), ctypes.create_unicode_buffer(9)
            window_process(window, ctypes.byref(pid))
            class_name(window, name, len(name))
            if pid.value == self.pid and name.value == "Valve001":
                send_message(window, 0x4A, None, ctypes.byref(data), 2, 3000, None)  # WM_COPYDATA, if it is not hung
            return True

        enumerate_windows(each_window(send), None)

    def stop(self):
        """Ends it and everything it started."""
        if self.job:
            close_handle(self.job)
            self.job = None
            self.exited(10)
