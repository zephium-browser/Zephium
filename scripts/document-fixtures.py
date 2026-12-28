"""Generate disposable PDF viewer cases. No network, viewer or existing files."""
import base64
import os
from pathlib import Path
import tempfile


def sparse(file):
    if os.name == "nt":
        import ctypes
        import msvcrt
        returned = ctypes.c_uint32()
        device_control = ctypes.WinDLL("kernel32", use_last_error=True).DeviceIoControl
        handle = ctypes.c_void_p(msvcrt.get_osfhandle(file.fileno()))
        if not device_control(handle, 0x900C4, None, 0, None, 0, ctypes.byref(returned), None):
            raise ctypes.WinError(ctypes.get_last_error())
    file.seek(300 * 1024 * 1024)


def stream(content, kind=b""):
    return b"<< " + kind + b" /Length %d >>\nstream\n" % len(content) + content + b"\nendstream"


def ticket(path, large=False, scan=False, port=None, changed=False):
    first = b"""0.1 0.21 0.24 rg 30 380 360 190 re f
1 g BT /F 13 Tf 52 532 Td (COASTAL RAIL) Tj 0 -62 Td /F 30 Tf (Harbour to Hilltop) Tj
0 -48 Td /F 16 Tf (08:16     16 June     Seat 24A) Tj ET
0.14 g BT /F 18 Tf 50 326 Td (Passenger name) Tj 0 -115 Td (Ticket conditions) Tj ET"""
    if scan:
        first = b"q 360 0 0 480 30 60 cm /Image Do Q"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [7 0 R] /DR << /Font << /F 3 0 R >> >> /DA (/F 16 Tf 0 g) /NeedAppearances true >> >>",
        b"<< /Type /Pages /Kids [4 0 R 5 0 R] /Count 2 /MediaBox [0 0 420 600] /Resources << /Font << /F 3 0 R >> /XObject << /Image 10 0 R >> >> >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        b"<< /Type /Page /Parent 2 0 R /Contents 6 0 R " + (b"" if scan else b"/Annots [7 0 R 8 0 R]") + b" >>",
        b"<< /Type /Page /Parent 2 0 R /Contents 9 0 R >>",
        stream(first),
        b"<< /Type /Annot /Subtype /Widget /FT /Tx /Rect [50 265 370 308] /P 4 0 R /T (Passenger) /F 4 /MK << /BG [0.94] >> >>",
        b"<< /Type /Annot /Subtype /Link /Rect [50 204 205 232] /A << /S /URI /URI (https://ticket.invalid/terms) >> >>",
        stream(first if scan else b"BT /F 20 Tf 40 488 Td (Coastal Rail ticket conditions) Tj ET"),
        stream(bytes(40 if 10 < x < 82 and 12 < y < 62 and y % 6 < 2 else 235 for y in range(128) for x in range(96)),
               b"/Type /XObject /Subtype /Image /ColorSpace /DeviceGray /Width 96 /Height 128 /BitsPerComponent 8"),
    ]
    if port and not scan:
        # Keep the controls above the fold at fit-to-width. The walk locates
        # them from the coloured rectangle, independent of toolbar height.
        marker = b"0.6 0.18 0.1" if changed else b"0.1 0.21 0.24"
        objects[5] = stream(marker + b""" rg 30 500 360 80 re f
1 g BT /F 18 Tf 50 548 Td (COASTAL RAIL) Tj 0 -29 Td (Harbour to Hilltop) Tj ET
0.14 g BT /F 13 Tf 50 478 Td (Passenger name) Tj 0 -72 Td (Ticket conditions) Tj
200 0 Td (Local attachment) Tj ET""")
        base = f"http://127.0.0.1:{port}".encode()
        objects[8] = stream(b"0.6 0.18 0.1 rg 30 460 360 80 re f 1 g BT /F 18 Tf 50 488 Td (Coastal Rail ticket conditions) Tj ET")
        objects[6] = objects[6].replace(b"265 370 308", b"430 370 465")
        objects[7] = objects[7].replace(b"204 205 232", b"395 205 422").replace(
            b"https://ticket.invalid/terms", base + b"/link")
        objects[3] = objects[3].replace(b"8 0 R]", b"8 0 R 11 0 R 12 0 R]")
        objects.append(b"<< /Type /Annot /Subtype /Link /Rect [240 395 380 422] /A << /S /URI /URI (file:///invalid/adjacent.txt) >> >>")
        objects.append(b"<< /Type /Annot /Subtype /Link /Rect [240 470 380 492] /A << /S /SubmitForm /F (" +
                       base + b"/forbidden) >> >>")
    with path.open("xb") as file:
        file.write(b"%PDF-1.7\n%\xf0\xf1\xf2\xf3\n")
        offsets = []
        for number, item in enumerate(objects, 1):
            offsets.append(file.tell())
            file.write(b"%d 0 obj\n" % number + item + b"\nendobj\n")
        if large:
            sparse(file)
        start = file.tell()
        size = len(offsets) + 1
        file.write(b"xref\n0 %d\n0000000000 65535 f \n" % size)
        for offset in offsets:
            file.write(b"%010d 00000 n \n" % offset)
        file.write(b"trailer << /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (size, start))


# One rectangle drawn with a password-protected CGPDFContext. Both random
# passwords were discarded. Test dismissal, never entry or capture.
LOCKED = b"""
JVBERi0xLjYKJcTl8uXrp/Og0MTGCjQgMCBvYmoKPDwgL0xlbmd0aCA2NCAvRmlsdGVyIC9GbGF0
ZURlY29kZSA+PgpzdHJlYW0KH/cEgq+CHacmt5zVzpQL+AfYLKA5bXXbDp6TjPUL/QWXVrs5H9OY
Y+tsb7tst8fJ4l7s8qp3hMzlFAI1C7TNfwplbmRzdHJlYW0KZW5kb2JqCjEgMCBvYmoKPDwgL1R5
cGUgL1BhZ2UgL1BhcmVudCAyIDAgUiAvUmVzb3VyY2VzIDMgMCBSIC9Db250ZW50cyA0IDAgUiA+
PgplbmRvYmoKMyAwIG9iago8PCAvUHJvY1NldCBbIC9QREYgXSAvQ29sb3JTcGFjZSA8PCAvQ3Mx
IDUgMCBSID4+ID4+CmVuZG9iago2IDAgb2JqCjw8IC9OIDEgL0FsdGVybmF0ZSAvRGV2aWNlR3Jh
eSAvTGVuZ3RoIDM0MDggL0ZpbHRlciAvRmxhdGVEZWNvZGUgPj4Kc3RyZWFtCtkXqUiZ+8b14ysJ
YUnhpvI3kqfu958kyGnTCTP39n8kO8at17mWNOPnIEhY/KiKqMuM11wMqdZNIimCIQsPKi5dSQc1
klWZV7EiueZsySPLjZDKeOqfmH3aSaH+84/B+03x2mTbKPo2lnwBmeauBRBPp4bNamKHjx9sHckQ
gd742UFGc0fsyBN6sMn/1z/oUK74y0aXcbl/o2zY02/WZ+D5oTMNirhqtZplS1ol473bNqNByI0v
GMjZI569YzxYPF3ubWyXKnwNxzaeyIujAMFabheI8f51c7JUkcQjJaQLEnfxgFyj6Fy03bDuO8Pq
6xcqKF1BP1Uw0coKEIM18DIXhMKT6Kpp97jB8u5pKikRjfTWbIuThJ9GGAb9MQNZXPDHo4vPlOCW
hGmjZsXORGsXjxRRDbuSYUP3Q4cZipwcAHfCXkmQOTyk6CKWmZnTCXI6whc/dH6B7sxC60KtRU0+
gdFBCYope0GBZeZUAfJ2iBhyyVPrLYzL+shpK01VLw04SWEcgGP4D8DD79npxplQDhzQs655W7dT
O3DREoYKmu1ncl4jMeJsvMTEhcL9MWN558HZeD5aFKVJxRNAxJvISl2MwaGqEHjQfQ6Aq0LTZHb7
AMetd74i/FypiXrItOOZPJg1YhAXgk0wFyFxurVqKNaZS05XqRa7p6DewN74+WfDzNPytKOcXnA+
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
2uW1WSkxVtqGU79MeN+F1GiyJAxqQ2eM4D3LMZ+OHxooUMyb74uaNVOb2k99kSIyNsqZ5xEOq12D
LKopt4BuWpJvxFWlXHijsz406nvRQ2LGCiz5UwO6x0nvy3ES5XAjpZGRH2KbxcCa7He1Hleu0iyd
wYChL2KIrqDVXCg3P+ijBx4Q3av7NFymqMaXiKpOtccEigplbmRzdHJlYW0KZW5kb2JqCjUgMCBv
YmoKWyAvSUNDQmFzZWQgNiAwIFIgXQplbmRvYmoKMiAwIG9iago8PCAvVHlwZSAvUGFnZXMgL01l
ZGlhQm94IFswIDAgNDIwIDYwMF0gL0NvdW50IDEgL0tpZHMgWyAxIDAgUiBdID4+CmVuZG9iago3
IDAgb2JqCjw8IC9UeXBlIC9DYXRhbG9nIC9QYWdlcyAyIDAgUiAvVmVyc2lvbiAvMS42ID4+CmVu
ZG9iago4IDAgb2JqCjw8IC9Qcm9kdWNlciAoUmAqv6OzXDAyM8M5NiOvws2SatIhR1RlvXEz197l
vKNG7lxckJbAm5f2JyI7t5tze1wwMTA16FVcMDE3dCP3reVu86phm1wwMzQxwiOO7MrwM0A+VkKy
dapI31wwMTZXKQovQ3JlYXRpb25EYXRlIChsXDAxMYNwXDAwM989n75qWLcg3ztTXmiIniWnXDAy
MIBfUTbK+5Ooi1uO9lwwMjKXh1wwMDC4JFwwMTeqqFwwMjQuuT4pCi9Nb2REYXRlICiCbKFcMDE1
g+vna8LX/GrE7Ccw4sNCSLVcMDEyv8CRrv+c6n2Y91p2XDAxMnXOpz92j/ZmXDAyMmZrfGopID4+
CmVuZG9iago5IDAgb2JqCjw8IC9GaWx0ZXIgL1N0YW5kYXJkIC9WIDQgL1IgNCAvTGVuZ3RoIDEy
OCAvQ0YgPDwgL1N0ZENGIDw8IC9BdXRoRXZlbnQgL0RvY09wZW4KL0NGTSAvQUVTVjIgL0xlbmd0
aCAxNiA+PiA+PiAvU3RtRiAvU3RkQ0YgL1N0ckYgL1N0ZENGIC9FbmNyeXB0TWV0YWRhdGEgdHJ1
ZQovTyA8NGU1NTUxNzZkZTkyZWE1NjBhYTRlYzU4NWRiNzZiNDg2YTY3M2FmZDYwNzgzM2Q3ODQ1
MjNmMjA4ODcyZTViNj4gL1UgPDZlNDdmMzQzNTk3ODczNjExNTUwMmY3NmI4ZmM4YzVkMDAwMDAw
MDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDA+Ci9QIC00ID4+CmVuZG9iagp4cmVmCjAgMTAKMDAw
MDAwMDAwMCA2NTUzNSBmIAowMDAwMDAwMTU3IDAwMDAwIG4gCjAwMDAwMDM4NDkgMDAwMDAgbiAK
MDAwMDAwMDIzNyAwMDAwMCBuIAowMDAwMDAwMDIyIDAwMDAwIG4gCjAwMDAwMDM4MTQgMDAwMDAg
biAKMDAwMDAwMDMwNSAwMDAwMCBuIAowMDAwMDAzOTMyIDAwMDAwIG4gCjAwMDAwMDM5OTUgMDAw
MDAgbiAKMDAwMDAwNDI4MyAwMDAwMCBuIAp0cmFpbGVyCjw8IC9TaXplIDEwIC9Sb290IDcgMCBS
IC9FbmNyeXB0IDkgMCBSIC9JbmZvIDggMCBSIC9JRCBbIDw5NzA2NTMyNzAzN2I2MTNjZGE5M2Ji
MjM2M2MyYzY5Yz4KPDk3MDY1MzI3MDM3YjYxM2NkYTkzYmIyMzYzYzJjNjljPiBdID4+CnN0YXJ0
eHJlZgo0NjA0CiUlRU9GCg==
"""


def fixtures(root, port=None):
    ticket(root / "Ticket.pdf", port=port)
    if port:
        ticket(root / "Changed.pdf", port=port, changed=True)
    ticket(root / "Scan.pdf", scan=True)
    ticket(root / "Manual.PDF", large=True, port=port)
    (root / "Broken.pdf").write_bytes(b"%PDF-1.7\n1 0 obj\n<<")
    (root / "Empty.pdf").touch()
    (root / "Wrong.pdf").write_bytes(b"<html>not a PDF</html>")
    (root / "Wrong.txt").write_bytes((root / "Ticket.pdf").read_bytes())
    (root / "Locked.pdf").write_bytes(base64.b64decode(LOCKED))
    (root / "Print.html").write_text('<button onclick="window.print()">Print</button>')


if __name__ == "__main__":
    root = Path(tempfile.mkdtemp(prefix="viewer-cases-"))
    fixtures(root)
    print(root)
