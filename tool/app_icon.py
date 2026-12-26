"""Generate the app's layered tile in native icon formats with Python's stdlib."""
import struct
import zlib


def chunk(tag, data):
    body = tag + data
    return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))


def png(size):
    pixels = bytearray()
    for y in range(size):
        pixels.append(0)
        for x in range(size):
            xx, yy = (x + 0.5) / size, (y + 0.5) / size
            dx = max(0, abs(xx - .5) - .30)
            dy = max(0, abs(yy - .5) - .30)
            color = (35, 41, 52, 255) if dx*dx + dy*dy < .15**2 else (0, 0, 0, 0)
            for center, ink in ((.63, (65, 125, 193)), (.51, (112, 170, 229)), (.39, (187, 219, 250))):
                if abs(xx - .5) / .28 + abs(yy - center) / .15 < 1:
                    color = (*ink, 255)
            pixels.extend(color)
    header = struct.pack(">2I5B", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(pixels, 9)) + chunk(b"IEND", b"")


def generate(folder):
    folder.mkdir(exist_ok=True, parents=True)
    icons = {n: png(n) for n in (16, 32, 64, 128, 256, 512)}
    for name, n in (("icon", 256), ("32x32", 32), ("128x128", 128)):
        (folder / (name + ".png")).write_bytes(icons[n])
    entries = b"".join(tag + struct.pack(">I", len(icons[n])+8) + icons[n]
                       for tag, n in ((b"ic07", 128), (b"ic08", 256), (b"ic09", 512)))
    (folder / "icon.icns").write_bytes(b"icns" + struct.pack(">I", len(entries)+8) + entries)
    sizes = (16, 32, 64, 128, 256)
    directory = bytearray(struct.pack("<3H", 0, 1, len(sizes)))
    offset = 6 + 16 * len(sizes)
    for n in sizes:
        directory.extend(struct.pack("<4B2H2I", n % 256, n % 256, 0, 0, 1, 32, len(icons[n]), offset))
        offset += len(icons[n])
    (folder / "icon.ico").write_bytes(directory + b"".join(icons[n] for n in sizes))
