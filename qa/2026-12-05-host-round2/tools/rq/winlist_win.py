#!/usr/bin/env python3
"""Windows backend for reaper_qa.py: window enumeration and window capture.

  winlist_win.py list <pid>                print JSON [{id,title,width,height,layer}] for the PID's
                                           visible, titled top-level windows (layer is always 0;
                                           macOS layers have no Windows equivalent)
  winlist_win.py capture <hwnd> <out.png>  capture the window's client area to out.png

Uses only ctypes + Win32 (EnumWindows, PrintWindow with PW_RENDERFULLCONTENT). If PrintWindow
returns a black image (some composited windows), falls back to a screen grab of the window rect.
"""

import ctypes
import ctypes.wintypes as wt
import json
import sys

user32 = ctypes.windll.user32
gdi32 = ctypes.windll.gdi32

PW_RENDERFULLCONTENT = 2

# Become per-monitor-V2 DPI aware before reading any window metrics. Without this,
# on a >100% scaled display GetWindowRect returns logical (scaled-down) pixels while
# a DPI-aware target paints its full physical surface into the PrintWindow DC, so the
# capture is clipped to the top-left 1/scale portion and looks "zoomed in".
try:
    user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))  # DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
except Exception:
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)  # PROCESS_PER_MONITOR_DPI_AWARE
    except Exception:
        user32.SetProcessDPIAware()


def list_windows(pid):
    out = []
    EnumWindowsProc = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)

    def cb(hwnd, _):
        if not user32.IsWindowVisible(hwnd):
            return True
        wp = wt.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(wp))
        if wp.value != pid:
            return True
        n = user32.GetWindowTextLengthW(hwnd)
        if n <= 0:
            return True
        buf = ctypes.create_unicode_buffer(n + 1)
        user32.GetWindowTextW(hwnd, buf, n + 1)
        r = wt.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(r))
        out.append({"id": hwnd, "title": buf.value, "width": r.right - r.left,
                    "height": r.bottom - r.top, "layer": 0})
        return True

    user32.EnumWindows(EnumWindowsProc(cb), 0)
    return out


def capture(hwnd, path):
    r = wt.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    w, h = r.right - r.left, r.bottom - r.top
    if w <= 0 or h <= 0:
        raise SystemExit("window %s has no area" % hwnd)

    hwnd_screen = user32.GetDC(None)
    hdc = gdi32.CreateCompatibleDC(hwnd_screen)
    hbmp = gdi32.CreateCompatibleBitmap(hwnd_screen, w, h)
    gdi32.SelectObject(hdc, hbmp)
    ok = user32.PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT)

    class BITMAPINFOHEADER(ctypes.Structure):
        _fields_ = [("biSize", wt.DWORD), ("biWidth", wt.LONG), ("biHeight", wt.LONG),
                    ("biPlanes", wt.WORD), ("biBitCount", wt.WORD), ("biCompression", wt.DWORD),
                    ("biSizeImage", wt.DWORD), ("biXPelsPerMeter", wt.LONG), ("biYPelsPerMeter", wt.LONG),
                    ("biClrUsed", wt.DWORD), ("biClrImportant", wt.DWORD)]

    class BITMAPINFO(ctypes.Structure):
        _fields_ = [("bmiHeader", BITMAPINFOHEADER), ("bmiColors", wt.DWORD * 3)]

    bmi = BITMAPINFO()
    bmi.bmiHeader.biSize = ctypes.sizeof(BITMAPINFOHEADER)
    bmi.bmiHeader.biWidth = w
    bmi.bmiHeader.biHeight = -h  # top-down
    bmi.bmiHeader.biPlanes = 1
    bmi.bmiHeader.biBitCount = 32
    bmi.bmiHeader.biCompression = 0  # BI_RGB
    buf = (ctypes.c_byte * (w * h * 4))()
    gdi32.GetDIBits(hdc, hbmp, 0, h, buf, ctypes.byref(bmi), 0)  # DIB_RGB_COLORS
    gdi32.DeleteObject(hbmp)
    gdi32.DeleteDC(hdc)
    user32.ReleaseDC(None, hwnd_screen)

    from PIL import Image
    img = Image.frombuffer("RGBA", (w, h), bytes(buf), "raw", "BGRA", 0, 1)
    if not ok or len(set(img.convert("L").tobytes())) <= 1:
        # PrintWindow failed or returned a flat image: grab from the screen instead.
        from PIL import ImageGrab
        img = ImageGrab.grab(bbox=(r.left, r.top, r.right, r.bottom), all_screens=True)
    img.convert("RGB").save(path)


if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "list":
        print(json.dumps(list_windows(int(sys.argv[2]))))
    elif len(sys.argv) >= 4 and sys.argv[1] == "capture":
        capture(int(sys.argv[2]), sys.argv[3])
    else:
        sys.exit(__doc__)
