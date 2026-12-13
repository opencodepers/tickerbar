#!/usr/bin/env python3
"""Make assets/tickerbar.ico from assets/tickerbar.png.

The PNG is 64x64. This script writes one icon file with 16, 24, 32, 48, 64,
128 and 256 pixel images: small sizes are averaged down, large sizes are
smoothed up, and the 256 pixel image is stored as PNG so the file stays small.
Run it from the project root: python3 scripts/make-ico.py
"""

import struct
import zlib
from pathlib import Path

SOURCE = Path("assets/tickerbar.png")
TARGET = Path("assets/tickerbar.ico")
SIZES = [16, 24, 32, 48, 64, 128, 256]


def read_png(path):
    data = path.read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG"
    pos = 8
    header = None
    idat = b""
    palette = None
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos : pos + 8])
        body = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"PLTE":
            palette = body
        elif kind == b"IDAT":
            idat += body
        elif kind == b"IEND":
            break
    width, height, depth, colour, _, _, interlace = header
    assert depth == 8 and interlace == 0, "8-bit, non-interlaced PNG only"
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[colour]
    raw = zlib.decompress(idat)
    stride = width * channels
    rows = []
    previous = bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind = raw[start]
        line = bytearray(raw[start + 1 : start + 1 + stride])
        if kind == 1:
            for i in range(channels, stride):
                line[i] = (line[i] + line[i - channels]) & 0xFF
        elif kind == 2:
            for i in range(stride):
                line[i] = (line[i] + previous[i]) & 0xFF
        elif kind == 3:
            for i in range(stride):
                left = line[i - channels] if i >= channels else 0
                line[i] = (line[i] + ((left + previous[i]) >> 1)) & 0xFF
        elif kind == 4:
            for i in range(stride):
                a = line[i - channels] if i >= channels else 0
                b = previous[i]
                c = previous[i - channels] if i >= channels else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                guess = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                line[i] = (line[i] + guess) & 0xFF
        assert kind in (0, 1, 2, 3, 4), f"bad filter {kind}"
        rows.append(bytes(line))
        previous = line
    pixels = []
    for line in rows:
        for x in range(width):
            part = line[x * channels : (x + 1) * channels]
            if colour == 6:
                pixels.append(tuple(part))
            elif colour == 2:
                pixels.append((part[0], part[1], part[2], 255))
            elif colour == 0:
                pixels.append((part[0],) * 3 + (255,))
            elif colour == 4:
                pixels.append((part[0],) * 3 + (part[1],))
            else:
                i = part[0] * 3
                pixels.append((palette[i], palette[i + 1], palette[i + 2], 255))
    return width, height, pixels


def resize(width, height, pixels, size):
    """Separable tent filter. Averaging down and smoothing up share one path."""
    def weights(count, size):
        scale = count / size
        radius = max(1.0, scale)
        table = []
        for out in range(size):
            centre = (out + 0.5) * scale - 0.5
            taps = []
            for src in range(max(0, int(centre - radius) - 1), min(count, int(centre + radius) + 2)):
                weight = max(0.0, 1.0 - abs(src - centre) / radius)
                if weight > 0.0:
                    taps.append((src, weight))
            total = sum(w for _, w in taps) or 1.0
            table.append([(src, w / total) for src, w in taps])
        return table

    def sample(channel):
        rows = []
        for y in range(height):
            line = [pixels[y * width + x][channel] for x in range(width)]
            rows.append([sum(line[src] * w for src, w in taps) for taps in weights(width, size)])
        out = []
        for taps in weights(height, size):
            out.append([sum(rows[src][x] * w for src, w in taps) for x in range(size)])
        return out

    channels = [sample(c) for c in range(4)]
    return [
        tuple(
            min(255, max(0, int(round(channels[c][y][x]))))
            for c in range(4)
        )
        for y in range(size)
        for x in range(size)
    ]


def png_bytes(size, pixels):
    def chunk(kind, body):
        return (
            struct.pack(">I", len(body))
            + kind
            + body
            + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)
        )

    raw = b"".join(
        b"\x00" + bytes(v for x in range(size) for v in pixels[y * size + x])
        for y in range(size)
    )
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def bmp_bytes(size, pixels):
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    body = b"".join(
        bytes((b, g, r, a))
        for y in range(size - 1, -1, -1)
        for (r, g, b, a) in pixels[y * size : (y + 1) * size]
    )
    mask_row = (size + 31) // 32 * 4
    mask = bytes(mask_row * size)
    return header + body + mask


def main():
    width, height, pixels = read_png(SOURCE)
    images = []
    for size in SIZES:
        scaled = resize(width, height, pixels, size) if size != width else list(pixels)
        images.append((size, scaled))

    header = struct.pack("<HHH", 0, 1, len(images))
    entries = b""
    body = b""
    offset = 6 + 16 * len(images)
    for size, scaled in images:
        data = png_bytes(size, scaled) if size >= 256 else bmp_bytes(size, scaled)
        entries += struct.pack(
            "<BBBBHHII",
            size % 256,
            size % 256,
            0,
            0,
            1,
            32,
            len(data),
            offset,
        )
        body += data
        offset += len(data)
    TARGET.write_bytes(header + entries + body)
    print(f"wrote {TARGET} with sizes {', '.join(str(s) for s in SIZES)}")


if __name__ == "__main__":
    main()
