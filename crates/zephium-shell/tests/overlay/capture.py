"""Visible client pixels only. A window DC misses DirectComposition visuals."""
import ctypes as c
from ctypes import wintypes as w
import struct
import time


def page_pixels(bitmap, width, height, trip, index, *, released=None):
    """Sample our top-down BGRA capture against the three fills in page.html."""
    fraction = sampler(bitmap, width, height)
    state = trip[index]["state"]

    scale = state["scale"]

    def pixel(dip):
        return round(dip * scale) - 2  # crop() skips two client pixels

    x, y, w, h = state["bounds"]
    left, top = max(0, pixel(x)), max(0, pixel(y))
    right, bottom = min(width, pixel(x + w)), min(height, pixel(y + h))
    cx, cy, cw, ch, radius = released or state["card"]
    # Readback can land on an adjacent presentation. Check the common
    # interior and exterior, leaving the moving edge and its shadow alone.
    edges = ([cx + cw] if released else
             [t["state"]["edge_dip"] for t in trip[max(0, index - 1):index + 2]])
    foot = pixel(cy + ch)
    straight = min(bottom, pixel(cy + ch - radius))
    beside = fraction(max(left, pixel(max(edges) + radius)), top + 4, right - 4, straight)
    below = fraction(left + 4, foot + 4, min(right, left + round(cw * scale)), bottom - 4)
    inside = fraction(max(left, pixel(cx)) + 4, max(top, pixel(cy + radius)) + 4,
                      min(right, pixel(min(edges))) - 4, straight)
    return dict(beside=beside, below=below, inside=inside)


def sampler(bitmap, width, height):
    header = bitmap.read(54)
    if (len(header) != 54 or header[:2] != b"BM" or not 0 < width <= 1152
            or not 0 < height <= 2160 or struct.unpack_from("<IIiiHHI", header, 10)
            != (54, 40, width, -height, 1, 32, 0)):
        raise ValueError("Invalid capture bitmap")
    colors = ((68, 54, 25), (102, 178, 211), (171, 183, 119))

    def fraction(x0, y0, x1, y1):
        total = matches = 0
        for row in range(y0, y1, 7):
            bitmap.seek(54 + row * width * 4)
            data = bitmap.read(width * 4)
            if len(data) != width * 4:
                raise ValueError("Short capture")
            for col in range(x0, x1, 7):
                b, g, r = data[col * 4:col * 4 + 3]
                total += 1
                matches += any(abs(b - blue) <= 14 and abs(g - green) <= 14
                               and abs(r - red) <= 14 for blue, green, red in colors)
        return matches / total if total else None

    return fraction


def stack_pixels(bitmap, shot, state):
    width, height = shot["width"], shot["height"]
    fraction = sampler(bitmap, width, height)
    scale = state["scale"]

    def sample(x0, y0, x1, y1):
        left = shot["client_left"]
        return fraction(max(0, round(x0 * scale) - left), max(0, round(y0 * scale) - 2),
                        min(width, round(x1 * scale) - left), min(height, round(y1 * scale) - 2))

    # Use the same areas when the agent is alone and after it is gone.
    x, y, w, h, r = state["agent"]
    if shot["phase"] in ("right", "released"):
        return dict(agent=sample(x + r, y + r, x + w - r, y + h - r))
    x, y, w, h, r = state["card"]
    tx, ty, tw, th, tr = state["tip"]
    top = max(y + r, state["bounds"][1] + r)
    return dict(card=sample(x + r, top, tx - r, y + h - r),
                extension=sample(x + w + r, ty + tr, tx + tw - tr, ty + th - tr),
                page=sample(tx + tr, y + h + r, tx + tw - tr, y + h + 3 * r))


def capture(hwnd, pid, path, *, client_left=2):
    user, gdi = c.windll.user32, c.windll.gdi32

    def api(lib, name, result, *args):
        fn = getattr(lib, name)
        fn.restype, fn.argtypes = result, args
        return fn

    handle, integer = w.HANDLE, c.c_int
    foreground = api(user, "GetForegroundWindow", handle)
    owner = api(user, "GetWindowThreadProcessId", w.DWORD, handle, c.POINTER(w.DWORD))
    client = api(user, "GetClientRect", w.BOOL, handle, c.POINTER(w.RECT))
    screen = api(user, "ClientToScreen", w.BOOL, handle, c.POINTER(w.POINT))
    above = api(user, "GetWindow", handle, handle, w.UINT)
    visible = api(user, "IsWindowVisible", w.BOOL, handle)
    rect = api(user, "GetWindowRect", w.BOOL, handle, c.POINTER(w.RECT))
    get_dc = api(user, "GetDC", handle, handle)
    release = api(user, "ReleaseDC", integer, handle, handle)
    compatible = api(gdi, "CreateCompatibleDC", handle, handle)
    dib = api(gdi, "CreateDIBSection", handle, handle, c.c_void_p, w.UINT,
              c.POINTER(c.c_void_p), handle, w.DWORD)
    select = api(gdi, "SelectObject", handle, handle, handle)
    blit = api(gdi, "BitBlt", w.BOOL, handle, integer, integer, integer, integer,
               handle, integer, integer, w.DWORD)
    delete = api(gdi, "DeleteObject", w.BOOL, handle)
    delete_dc = api(gdi, "DeleteDC", w.BOOL, handle)

    def crop():
        process, box, origin = w.DWORD(), w.RECT(), w.POINT()
        if not owner(hwnd, c.byref(process)) or process.value != pid:
            raise RuntimeError("Capture window does not belong to the measured process")
        if foreground() != hwnd:
            raise RuntimeError("Measured window was in the background")
        if not client(hwnd, c.byref(box)) or not screen(hwnd, c.byref(origin)):
            raise RuntimeError("Cannot locate the measured client")
        inset = max(2, min(client_left, box.right - 1154))
        x, y = origin.x + inset, origin.y + 2
        width, height = min(1152, box.right - inset - 2), min(2160, box.bottom - 4)
        if min(width, height) < 64:
            raise RuntimeError("Measured window is too small")
        # Reject even partial occlusion by another top-level window. Check
        # again after the copy, before storing any pixels.
        other = hwnd
        for _ in range(512):
            other = above(other, 3)  # GW_HWNDPREV
            if not other:
                return x, y, width, height, inset
            if visible(other):
                if not rect(other, c.byref(box)) or (
                        box.left < x + width and box.right > x and
                        box.top < y + height and box.bottom > y):
                    raise RuntimeError("Another window overlaps the measured client")
        raise RuntimeError("Cannot verify client visibility")

    x, y, width, height, inset = crop()
    size = 4 * width * height
    info = struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, size, 0, 0, 0, 0)
    bits = c.c_void_p()
    source = get_dc(None)
    memory = bitmap = old = None
    try:
        if source:
            memory = compatible(source)
            bitmap = dib(source, info, 0, c.byref(bits), None, 0)
        if not (memory and bitmap and bits.value):
            raise RuntimeError("Cannot allocate capture bitmap")
        old = select(memory, bitmap)
        start = time.time_ns() / 1e6
        if not old or not blit(memory, 0, 0, width, height, source, x, y, 0x40CC0020):
            raise RuntimeError("BitBlt failed")
        gdi.GdiFlush()
        end = time.time_ns() / 1e6
        if crop() != (x, y, width, height, inset):
            raise RuntimeError("Measured window moved during capture")
        with path.open("xb") as file:
            file.write(struct.pack("<2sIHHI", b"BM", 54 + size, 0, 0, 54))
            file.write(info)
            file.write(c.string_at(bits, size))
        return dict(file=path.name, client_left=inset, start_ms=start, end_ms=end, x=x, y=y, width=width, height=height)
    finally:
        if old:
            select(memory, old)
        if bitmap:
            delete(bitmap)
        if memory:
            delete_dc(memory)
        if source:
            release(None, source)
