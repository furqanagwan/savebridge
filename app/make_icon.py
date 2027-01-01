"""Draws the app's icon into assets/: a flat green disc with an S cut out whose ends are the
two arrows of a transfer. Standard library only; run it again after changing a number."""
import math
import struct
import zlib
from pathlib import Path

GREEN = (10, 178, 0)
SIZES = (16, 20, 24, 32, 40, 48, 64, 256)


def in_triangle(x, y, a, b, c):
    sides = [(q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0]) for p, q in ((a, b), (b, c), (c, a))]
    return all(s >= 0 for s in sides) or all(s <= 0 for s in sides)


def in_symbol(x, y, half_width, head):
    """The S, in a disc of radius 1 around the origin. Its lower half is its upper half, turned."""
    bend, bar_end, tip = 0.29, 0.26, 0.64
    for turn in (1, -1):
        u, v = x * turn, y * turn
        bar = 0 <= u <= bar_end and abs(v + 2 * bend) <= half_width
        bow = u <= 0 and abs(math.hypot(u, v + bend) - bend) <= half_width
        if bar or bow or in_triangle(u, v, (bar_end, -2 * bend - head), (tip, -2 * bend), (bar_end, -2 * bend + head)):
            return True
    return False


def png(size):
    # Small icons get a heavier symbol, so that it stays readable.
    half_width, head = (0.155, 0.30) if size <= 24 else (0.13, 0.28)
    samples = 8 if size < 100 else 4
    steps = [(i + 0.5) / (size * samples) * 2 - 1 for i in range(size * samples)]
    rows = []
    for top in range(0, len(steps), samples):
        row = bytearray([0])
        for left in range(0, len(steps), samples):
            hits = sum(x * x + y * y <= 1 and not in_symbol(x, y, half_width, head)
                       for y in steps[top:top + samples] for x in steps[left:left + samples])
            row += bytes((*GREEN, round(255 * hits / samples ** 2)))
        rows.append(bytes(row))

    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))

    header = struct.pack('>IIBBBBB', size, size, 8, 6, 0, 0, 0)
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', header) + chunk(b'IDAT', zlib.compress(b''.join(rows), 9))
            + chunk(b'IEND', b''))


def ico(images):
    out = struct.pack('<HHH', 0, 1, len(images))
    offset = 6 + 16 * len(images)
    for size, data in images:
        out += struct.pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    return out + b''.join(data for _, data in images)


if __name__ == '__main__':
    assets = Path(__file__).with_name('assets')
    drawn = [(size, png(size)) for size in SIZES]
    (assets / 'savebridge.ico').write_bytes(ico(drawn))
    (assets / 'savebridge.png').write_bytes(drawn[-1][1])
    print('icon written')
