"""The seat on Windows (standard library and ctypes only): keys, the pointer and screenshots of the browser's window
in the session you run it in (the Windows VM's desktop; there is no invisible display to share, so the VM is it).
Written without a Windows machine at hand: not run yet. Pairs with common.LinuxSeat (same methods).

  keys, buttons, wheel, pointer  SendInput (real input, as the Linux seat's RemoteDesktop session gives)
  shot                           PrintWindow with PW_RENDERFULLCONTENT of the browser's top-level window (it renders
                                 a window that is covered, and the DirectComposition layers Chromium draws), written
                                 as PNG with zlib; a window that comes out all black is copied from the screen
                                 instead (BitBlt with CAPTUREBLT: the window must be showing)
"""
import ctypes
import struct
import sys
import time
import zlib
from ctypes import wintypes

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)

INPUT_MOUSE, INPUT_KEYBOARD = 0, 1
KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP = 0x1, 0x2
MOUSEEVENTF = {"move": 0x1, "left": (0x2, 0x4), "right": (0x8, 0x10), "middle": (0x20, 0x40), "wheel": 0x800,
               "hwheel": 0x1000, "absolute": 0x8000}
WHEEL_DELTA = 120
PW_RENDERFULLCONTENT = 0x2
SRCCOPY, CAPTUREBLT = 0x00CC0020, 0x40000000
DIB_RGB_COLORS, BI_RGB = 0, 0
SM_CXSCREEN, SM_CYSCREEN = 0, 1

# named keys -> (virtual key, extended); a single character goes through VkKeyScanW
VK = {"ctrl": (0xA2, False), "shift": (0xA0, False), "alt": (0xA4, False), "super": (0x5B, True),
      "escape": (0x1B, False), "up": (0x26, True), "down": (0x28, True), "tab": (0x09, False),
      "space": (0x20, False), "backspace": (0x08, False), "f11": (0x7A, False), "f12": (0x7B, False),
      "return": (0x0D, False), "\n": (0x0D, False)}


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG), ("mouseData", wintypes.DWORD),
                ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD), ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class _Union(ctypes.Union):
    _fields_ = [("mi", MOUSEINPUT), ("ki", KEYBDINPUT)]


class INPUT(ctypes.Structure):
    _anonymous_ = ("u",)
    _fields_ = [("type", wintypes.DWORD), ("u", _Union)]


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", wintypes.DWORD), ("biWidth", wintypes.LONG), ("biHeight", wintypes.LONG),
                ("biPlanes", wintypes.WORD), ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
                ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", wintypes.LONG),
                ("biYPelsPerMeter", wintypes.LONG), ("biClrUsed", wintypes.DWORD),
                ("biClrImportant", wintypes.DWORD)]


user32.SendInput.argtypes = [wintypes.UINT, ctypes.POINTER(INPUT), ctypes.c_int]
user32.GetWindowDC.restype = wintypes.HDC
user32.GetDC.restype = wintypes.HDC
user32.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
user32.PrintWindow.argtypes = [wintypes.HWND, wintypes.HDC, wintypes.UINT]
gdi32.CreateCompatibleDC.restype = wintypes.HDC
gdi32.CreateCompatibleBitmap.restype = wintypes.HBITMAP
gdi32.SelectObject.argtypes = [wintypes.HDC, wintypes.HGDIOBJ]
gdi32.SelectObject.restype = wintypes.HGDIOBJ
gdi32.DeleteObject.argtypes = [wintypes.HGDIOBJ]
gdi32.DeleteDC.argtypes = [wintypes.HDC]
gdi32.BitBlt.argtypes = [wintypes.HDC, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wintypes.HDC,
                         ctypes.c_int, ctypes.c_int, wintypes.DWORD]
gdi32.GetDIBits.argtypes = [wintypes.HDC, wintypes.HBITMAP, wintypes.UINT, wintypes.UINT, ctypes.c_void_p,
                            ctypes.POINTER(BITMAPINFOHEADER), wintypes.UINT]


def png(width, height, bgra):
    """A PNG (RGB) from top-down BGRA bytes."""
    rows = []
    for y in range(height):
        row = bgra[y * width * 4:(y + 1) * width * 4]
        rgb = bytearray(width * 3)
        rgb[0::3], rgb[1::3], rgb[2::3] = row[2::4], row[1::4], row[0::4]
        rows.append(b"\0" + bytes(rgb))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(b"".join(rows), 6)) + chunk(b"IEND", b""))


class WindowsSeat:
    """Keys, the pointer and screenshots in this session; `tool` names the caller in errors."""

    def __init__(self, tool):
        self.tool, self.pid = tool, None
        user32.SetProcessDPIAware()  # physical pixels, as the browser's own
        self.size = (user32.GetSystemMetrics(SM_CXSCREEN), user32.GetSystemMetrics(SM_CYSCREEN))

    def attach(self, pid):
        """The browser the seat serves is process `pid`: its window is what shots capture and keys go to."""
        self.pid = pid

    def window(self, wait=30):
        """(handle, rectangle) of the browser's biggest visible top-level window (Chrome_WidgetWin_1), waited for."""
        end = time.time() + wait
        while True:
            found = []

            @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
            def visit(hwnd, _):
                owner, name, rect = wintypes.DWORD(), ctypes.create_unicode_buffer(64), wintypes.RECT()
                user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
                user32.GetClassNameW(hwnd, name, 64)
                user32.GetWindowRect(hwnd, ctypes.byref(rect))
                area = (rect.right - rect.left) * (rect.bottom - rect.top)
                if (owner.value == self.pid and name.value == "Chrome_WidgetWin_1" and user32.IsWindowVisible(hwnd)
                        and area > 0):
                    found.append((area, hwnd, rect))
                return True

            user32.EnumWindows(visit, 0)
            if found or time.time() > end:
                break
            time.sleep(0.2)
        if not found:
            sys.exit(f"{self.tool}: no window of the browser (process {self.pid}) came up")
        return max(found, key=lambda f: f[0])[1:]

    def focus(self):
        """The browser's window is the foreground window, where keys and the wheel go."""
        hwnd, _ = self.window()
        user32.ShowWindow(hwnd, 9)  # SW_RESTORE, for a minimised window
        user32.SetForegroundWindow(hwnd)

    def send(self, *inputs):
        array = (INPUT * len(inputs))(*inputs)
        if user32.SendInput(len(inputs), array, ctypes.sizeof(INPUT)) != len(inputs):
            raise ctypes.WinError(ctypes.get_last_error())

    @staticmethod
    def mouse(flags, data=0, dx=0, dy=0):
        return INPUT(type=INPUT_MOUSE, mi=MOUSEINPUT(dx, dy, data & 0xFFFFFFFF, flags, 0, 0))

    @staticmethod
    def keyboard(vk, extended, up):
        flags = (KEYEVENTF_EXTENDEDKEY if extended else 0) | (KEYEVENTF_KEYUP if up else 0)
        return INPUT(type=INPUT_KEYBOARD, ki=KEYBDINPUT(vk, 0, flags, 0, 0))

    def key(self, chords):
        """One or more chords, space-separated (`ctrl+k h e l l o`), sent in one batch: no gap between them."""
        self.focus()
        inputs = []
        for chord in [chords] if len(chords) == 1 else chords.split():
            keys = [VK[k] if k in VK else (user32.VkKeyScanW(ord(k)) & 0xFF, False)
                    for k in ([chord] if len(chord) == 1 else chord.split("+"))]
            inputs += [self.keyboard(vk, ext, False) for vk, ext in keys]
            inputs += [self.keyboard(vk, ext, True) for vk, ext in reversed(keys)]
        self.send(*inputs)

    def pointer(self, x, y):
        """The pointer to the screen's pixel x, y (absolute input is 0..65535 over the primary display)."""
        nx = round(int(x) * 65535 / max(self.size[0] - 1, 1))
        ny = round(int(y) * 65535 / max(self.size[1] - 1, 1))
        self.send(self.mouse(MOUSEEVENTF["move"] | MOUSEEVENTF["absolute"], dx=nx, dy=ny))

    def nudge(self, dx, dy):
        """The pointer by dx, dy from where it is: a held button stays held."""
        self.send(self.mouse(MOUSEEVENTF["move"], dx=int(float(dx)), dy=int(float(dy))))

    def button(self, name, phase="click"):
        """Button `name` (left, right, middle) where the pointer is: pressed and released (click), or only pressed
        (down) or released (up)."""
        down, up = MOUSEEVENTF[name]
        self.send(*[self.mouse(f) for f in {"click": (down, up), "down": (down,), "up": (up,)}[phase]])

    def click(self):
        self.focus()
        self.button("left")

    def wheel(self, notches, sideways=False):
        """The wheel, `notches` notches: down for more than 0 (Windows counts up as positive), right for more than 0
        when sideways."""
        n = int(notches)
        self.send(self.mouse(MOUSEEVENTF["hwheel"] if sideways else MOUSEEVENTF["wheel"],
                             data=(n if sideways else -n) * WHEEL_DELTA))

    def shot(self, path):
        """The browser's window as a PNG at `path`; returns once it is written."""
        hwnd, rect = self.window()
        width, height = rect.right - rect.left, rect.bottom - rect.top
        window_dc = user32.GetWindowDC(hwnd)
        dc = gdi32.CreateCompatibleDC(window_dc)
        bitmap = gdi32.CreateCompatibleBitmap(window_dc, width, height)
        old = gdi32.SelectObject(dc, bitmap)
        header = BITMAPINFOHEADER(ctypes.sizeof(BITMAPINFOHEADER), width, -height, 1, 32, BI_RGB, 0, 0, 0, 0, 0)
        pixels = ctypes.create_string_buffer(width * height * 4)
        try:
            user32.PrintWindow(hwnd, dc, PW_RENDERFULLCONTENT)
            gdi32.GetDIBits(dc, bitmap, 0, height, pixels, ctypes.byref(header), DIB_RGB_COLORS)
            if not any(pixels.raw[::997]):
                # all black: PrintWindow drew none of the GPU's layers; the screen has them
                screen = user32.GetDC(None)
                gdi32.BitBlt(dc, 0, 0, width, height, screen, rect.left, rect.top, SRCCOPY | CAPTUREBLT)
                gdi32.GetDIBits(dc, bitmap, 0, height, pixels, ctypes.byref(header), DIB_RGB_COLORS)
                user32.ReleaseDC(None, screen)
        finally:
            gdi32.SelectObject(dc, old)
            gdi32.DeleteObject(bitmap)
            gdi32.DeleteDC(dc)
            user32.ReleaseDC(hwnd, window_dc)
        with open(path, "wb") as f:
            f.write(png(width, height, pixels.raw))

    def close(self):
        pass
