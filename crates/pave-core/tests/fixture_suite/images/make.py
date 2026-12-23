# Copyright 2026 Matias Miranda Noriega (NullPtrError)
# SPDX-License-Identifier: MPL-2.0
"""Makes the pictures in this folder. Needs Pillow with OpenJPEG and libtiff.

    python make.py

The JPEG 2000 files show a gradient from dark blue to light yellow. The others are the data of
images with one bit for each pixel: black on the left, white on the right, with a wavy border.
"""
import io
import math
import pathlib
import struct

from PIL import Image, TiffImagePlugin

HERE = pathlib.Path(__file__).parent
WIDTH, HEIGHT = 96, 24


def gradient():
    image = Image.new("RGB", (WIDTH, HEIGHT))
    for y in range(HEIGHT):
        for x in range(WIDTH):
            part = (x + y / 4) / (WIDTH + HEIGHT / 4)
            image.putpixel((x, y), (int(20 + 230 * part), int(30 + 210 * part), int(120 + 60 * part)))
    return image


def is_black(x, y):
    return x < WIDTH // 2 + round(3 * math.sin(y / 3))


def fax(compression, options=0):
    """The data of the only strip of a TIFF file."""
    image = Image.new("1", (WIDTH, HEIGHT))
    image.putdata([0 if is_black(x, y) else 255 for y in range(HEIGHT) for x in range(WIDTH)])
    # 0 is white, as in a PDF file without /BlackIs1.
    tags = TiffImagePlugin.ImageFileDirectory_v2()
    tags[262] = 0
    if options:
        tags[292] = options
    file = io.BytesIO()
    image.save(file, "TIFF", compression=compression, tiffinfo=tags, strip_size=1 << 20)
    tiff = Image.open(io.BytesIO(file.getvalue()))
    [start], [length] = tiff.tag_v2[273], tiff.tag_v2[279]
    assert tiff.tag_v2.get(266, 1) == 1 and tiff.tag_v2[262] == 0
    return file.getvalue()[start : start + length]


# The states of the arithmetic coder (ITU-T T.88, Table E.1): the probability, the next state after
# the more and the less probable symbol, and whether their roles change.
STATES = [
    (0x5601, 1, 1, 1), (0x3401, 2, 6, 0), (0x1801, 3, 9, 0), (0x0AC1, 4, 12, 0),
    (0x0521, 5, 29, 0), (0x0221, 38, 33, 0), (0x5601, 7, 6, 1), (0x5401, 8, 14, 0),
    (0x4801, 9, 14, 0), (0x3801, 10, 14, 0), (0x3001, 11, 17, 0), (0x2401, 12, 18, 0),
    (0x1C01, 13, 20, 0), (0x1601, 29, 21, 0), (0x5601, 15, 14, 1), (0x5401, 16, 14, 0),
    (0x5101, 17, 15, 0), (0x4801, 18, 16, 0), (0x3801, 19, 17, 0), (0x3401, 20, 18, 0),
    (0x3001, 21, 19, 0), (0x2801, 22, 19, 0), (0x2401, 23, 20, 0), (0x2201, 24, 21, 0),
    (0x1C01, 25, 22, 0), (0x1801, 26, 23, 0), (0x1601, 27, 24, 0), (0x1401, 28, 25, 0),
    (0x1201, 29, 26, 0), (0x1101, 30, 27, 0), (0x0AC1, 31, 28, 0), (0x09C1, 32, 29, 0),
    (0x08A1, 33, 30, 0), (0x0521, 34, 31, 0), (0x0441, 35, 32, 0), (0x02A1, 36, 33, 0),
    (0x0221, 37, 34, 0), (0x0141, 38, 35, 0), (0x0111, 39, 36, 0), (0x0085, 40, 37, 0),
    (0x0049, 41, 38, 0), (0x0025, 42, 39, 0), (0x0015, 43, 40, 0), (0x0009, 44, 41, 0),
    (0x0005, 45, 42, 0), (0x0001, 45, 43, 0), (0x5601, 46, 46, 0),
]


class Coder:
    """The arithmetic encoder of ITU-T T.88, Annex E."""

    def __init__(self):
        self.a, self.c, self.ct = 0x8000, 0, 12
        self.out = bytearray([0])
        self.contexts = {}

    def encode(self, context, bit):
        index, likely = self.contexts.get(context, (0, 0))
        size, after_more, after_less, switch = STATES[index]
        self.a -= size
        if bit == likely:
            if self.a & 0x8000:
                self.c += size
                return
            if self.a < size:
                self.a = size
            else:
                self.c += size
            index = after_more
        else:
            if self.a < size:
                self.c += size
            else:
                self.a = size
            if switch:
                likely = 1 - likely
            index = after_less
        self.contexts[context] = (index, likely)
        while True:
            self.a = self.a << 1 & 0xFFFF
            self.c <<= 1
            self.ct -= 1
            if self.ct == 0:
                self.write()
            if self.a & 0x8000:
                break

    def write(self):
        if self.out[-1] != 0xFF and self.c >= 0x8000000:
            self.out[-1] += 1
            self.c &= 0x7FFFFFF
        if self.out[-1] == 0xFF:
            self.out.append(self.c >> 20 & 0xFF)
            self.c &= 0xFFFFF
            self.ct = 7
        else:
            self.out.append(self.c >> 19 & 0xFF)
            self.c &= 0x7FFFF
            self.ct = 8

    def finish(self):
        top = self.c + self.a
        self.c |= 0xFFFF
        if self.c >= top:
            self.c -= 0x8000
        for _ in range(2):
            self.c <<= self.ct
            self.write()
        data = self.out[1:]
        if data[-1] == 0xFF:
            data = data[:-1]
        return bytes(data) + b"\xff\xac"


def region(data, flags):
    """A JBIG2 stream for a PDF file: a page and one generic region (ITU-T T.88, 7.4.6)."""
    page = struct.pack(">IIIIBH", WIDTH, HEIGHT, 0, 0, 0, 0)
    area = struct.pack(">IIIIB", WIDTH, HEIGHT, 0, 0, 0)
    body = area + bytes([flags]) + data
    head = lambda number, kind, size: struct.pack(">IBBBI", number, kind, 0, 1, size)
    return head(0, 48, len(page)) + page + head(1, 38, len(body)) + body


def arithmetic():
    """The picture with template 0 and the usual adaptive pixels."""
    coder = Coder()
    pixel = lambda x, y: int(0 <= x < WIDTH and y >= 0 and is_black(x, y))
    near = [(-1, 0), (-2, 0), (-3, 0), (-4, 0), (3, -1), (2, -1), (1, -1), (0, -1), (-1, -1)]
    near += [(-2, -1), (-3, -1), (2, -2), (1, -2), (0, -2), (-1, -2), (-2, -2)]
    for y in range(HEIGHT):
        for x in range(WIDTH):
            context = sum(pixel(x + dx, y + dy) << n for n, (dx, dy) in enumerate(near))
            coder.encode(context, pixel(x, y))
    adaptive = bytes([3, 0xFF, 0xFD, 0xFF, 2, 0xFE, 0xFE, 0xFE])
    return region(adaptive + coder.finish(), 0)


def main():
    picture = gradient()
    picture.save(HERE / "lossless.jp2", irreversible=False)
    picture.save(HERE / "lossy.jp2", irreversible=True, quality_mode="rates", quality_layers=[12])
    group_4 = fax("group4")
    (HERE / "group4.fax").write_bytes(group_4)
    (HERE / "group3.fax").write_bytes(fax("group3"))
    (HERE / "group3-2d.fax").write_bytes(fax("group3", 1))
    (HERE / "arithmetic.jbig2").write_bytes(arithmetic())
    (HERE / "mmr.jbig2").write_bytes(region(group_4, 1))


main()
