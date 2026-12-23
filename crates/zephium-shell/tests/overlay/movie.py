"""Generate a silent, two-second local AVC track with no external inputs.

Each frame is an independent baseline IDR slice. I_PCM macroblocks carry
literal YUV samples, which keeps the fixture reproducible without a codec
dependency. Write one frame at a time, in a single MP4 chunk.
"""
from struct import pack

FPS = 30
FRAMES = FPS * 2
COLS, ROWS = 16, 9
WIDTH, HEIGHT = COLS * 16, ROWS * 16


def box(kind, *parts):
    return pack(">I4s", 8 + sum(map(len, parts)), kind) + b"".join(parts)


def ue(n):
    value = f"{n + 1:b}"
    return "0" * (len(value) - 1) + value


def aligned(bits):
    return int(bits.ljust((len(bits) + 7) // 8 * 8, "0"), 2).to_bytes((len(bits) + 7) // 8, "big")


def block(r, g, b):
    # Limited-range BT.601, 4:2:0. None of the samples require escaping.
    y = round(16 + .257 * r + .504 * g + .098 * b)
    u = round(128 - .148 * r - .291 * g + .439 * b)
    v = round(128 + .439 * r - .368 * g - .071 * b)
    return bytes([y]) * 256 + bytes([u]) * 64 + bytes([v]) * 64


PALETTE = (block(25, 54, 68), block(211, 178, 102), block(119, 183, 171))


def frame(index):
    # first_mb, I slice, PPS, frame_num, idr_pic_id, reference flags, QP.
    header = ue(0) + ue(2) + ue(0) + "0000" + ue(index % 2) + "00" + ue(0)
    data = bytearray(b"\x65")
    for row in range(ROWS):
        for col in range(COLS):
            data.extend(aligned(header + ue(25)))  # mb_type = I_PCM
            header = ""
            stripe = (col - index) % 5
            color = 2 if (row + index // 3) % 5 == 0 else int(stripe < 2)
            data.extend(PALETTE[color])
    data.append(0x80)
    return pack(">I", len(data)) + data


def write_movie(path):
    # Baseline level 3.2, 4-bit frame numbers, POC type 2, progressive.
    sps = b"\x67\x42\xc0\x20" + aligned(
        ue(0) + ue(0) + ue(2) + ue(1) + "0" + ue(COLS - 1) + ue(ROWS - 1) + "11001")
    pps = b"\x68" + aligned(ue(0) * 2 + "00" + ue(0) * 3 + "000" + ue(0) * 3 + "0001")
    config = box(b"avcC", b"\x01", sps[1:4], b"\xff\xe1", pack(">H", len(sps)),
                 sps, b"\x01", pack(">H", len(pps)), pps)
    sample = box(b"avc1", bytes(6), pack(">H", 1), bytes(16),
                 pack(">HHIIIH", WIDTH, HEIGHT, 72 << 16, 72 << 16, 0, 1),
                 bytes(32), pack(">HH", 24, 65535), config)
    identity = pack(">9I", 65536, 0, 0, 0, 65536, 0, 0, 0, 1 << 30)
    timing = pack(">II", FPS, FRAMES)
    movie = box(b"mvhd", bytes(12), timing, pack(">IH", 65536, 256), bytes(10),
                identity, bytes(24), pack(">I", 2))
    track = box(b"tkhd", pack(">6I", 7, 0, 0, 1, 0, FRAMES), bytes(16), identity,
                pack(">II", WIDTH << 16, HEIGHT << 16))
    media = box(b"mdhd", bytes(12), timing, b"\x55\xc4\0\0")
    handler = box(b"hdlr", bytes(8), b"vide", bytes(12), b"Motion\0")
    video = box(b"vmhd", pack(">III", 1, 0, 0))
    refs = box(b"dinf", box(b"dref", pack(">II", 0, 1), box(b"url ", pack(">I", 1))))
    file_type = box(b"ftyp", b"isom", bytes(4), b"isomiso2avc1mp41")
    sizes = [len(frame(i)) for i in range(2)] * (FRAMES // 2)

    def metadata(offset):
        table = box(b"stbl", box(b"stsd", pack(">II", 0, 1), sample),
                    box(b"stts", pack(">4I", 0, 1, FRAMES, 1)),
                    box(b"stsc", pack(">5I", 0, 1, 1, FRAMES, 1)),
                    box(b"stsz", pack(">III", 0, 0, FRAMES), pack(f">{FRAMES}I", *sizes)),
                    box(b"stco", pack(">III", 0, 1, offset)))
        info = box(b"minf", video, refs, table)
        return box(b"moov", movie, box(b"trak", track, box(b"mdia", media, handler, info)))

    with path.open("xb") as file:
        file.write(file_type)
        file.write(metadata(len(file_type) + len(metadata(0)) + 8))
        file.write(pack(">I4s", sum(sizes) + 8, b"mdat"))
        for index in range(FRAMES):
            file.write(frame(index))
