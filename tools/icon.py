"""画程序图标：python tools/icon.py [预览.png]。只用标准库，写出 assets/icon.ico 和 assets/icon.png。

一张唱片，浅底。小尺寸的唱片画得更大，去掉反光的纹路，缩小后不糊。"""
import math, struct, sys, zlib

def mix(a, b, t):
    t = max(0.0, min(1.0, t))
    return tuple(x + (y - x) * t for x, y in zip(a, b))
def rgb(h):
    return ((h >> 16) & 255, (h >> 8) & 255, h & 255)

TOP, LOW, EDGE = rgb(0xFCFDFD), rgb(0xDCE5E9), rgb(0xB9C7CE)
DISC, LABEL, SHINE = rgb(0x2B4350), rgb(0x8FAFBD), rgb(0x7C919C)

def color(x, y, small):
    """坐标 -1..1，返回颜色和不透明度"""
    n = 5.0  # 比圆角矩形更柔和的外形
    edge = (abs(x / 0.94) ** n + abs(y / 0.94) ** n) ** (1 / n)
    if edge > 1:
        return (0, 0, 0), 0.0
    r = math.hypot(x, y)
    disc, label, hole = (0.76, 0.33, 0.115) if small else (0.68, 0.25, 0.06)
    if r < hole:
        return TOP, 1.0
    if r < label:
        return LABEL, 1.0
    if r < disc:
        a = math.degrees(math.atan2(y, x))
        if not small and (-80 < a < -10 or 100 < a < 170) and any(abs(r - g) < 0.012 for g in (0.36, 0.46, 0.56)):
            return SHINE, 1.0
        return DISC, 1.0
    c = mix(TOP, LOW, (y + x * 0.35 + 1.1) / 2.2)
    # 边上一圈细线，放在白底上也看得出边
    return mix(c, EDGE, 0.75) if edge > (0.93 if small else 0.982) else c, 1.0

def draw(size):
    small, k = size <= 32, 8 if size <= 64 else 4
    out = bytearray()
    for j in range(size):
        for i in range(size):
            s, a = [0.0] * 3, 0.0
            for v in range(k):
                for u in range(k):
                    c, o = color((i + (u + .5) / k) / size * 2 - 1, (j + (v + .5) / k) / size * 2 - 1, small)
                    a += o
                    for q in range(3):
                        s[q] += c[q] * o
            out += bytes(round(q / a) if a else 0 for q in s) + bytes([round(a / k / k * 255)])
    return bytes(out)

def png(w, h, px):
    part = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    rows = b''.join(b'\0' + px[y * w * 4:(y + 1) * w * 4] for y in range(h))
    return b'\x89PNG\r\n\x1a\n' + part(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)) + part(b'IDAT', zlib.compress(rows, 9)) + part(b'IEND', b'')

def bmp(n, px):
    """小尺寸用位图格式，资源管理器和托盘都认"""
    rows = b''.join(bytes(b for x in range(n) for b in (px[(y * n + x) * 4 + 2], px[(y * n + x) * 4 + 1], px[(y * n + x) * 4], px[(y * n + x) * 4 + 3])) for y in range(n - 1, -1, -1))
    mask = bytes(((n + 31) // 32) * 4 * n)
    return struct.pack('<IiiHHIIiiII', 40, n, n * 2, 1, 32, 0, len(rows) + len(mask), 0, 0, 0, 0) + rows + mask

sizes = [16, 20, 24, 32, 40, 48, 64, 256]
made = {n: draw(n) for n in sizes}
data = [png(n, n, made[n]) if n == 256 else bmp(n, made[n]) for n in sizes]
at, head = 6 + 16 * len(sizes), b''
for n, d in zip(sizes, data):
    head += struct.pack('<BBBBHHII', n % 256, n % 256, 0, 0, 1, 32, len(d), at)
    at += len(d)
open('assets/icon.ico', 'wb').write(struct.pack('<HHH', 0, 1, len(sizes)) + head + b''.join(data))
open('assets/icon.png', 'wb').write(png(256, 256, made[256]))
if len(sys.argv) > 1:
    # 预览：浅底和深底各一排，小尺寸再放大四倍
    W, H = 760, 620
    sheet = bytearray()
    for y in range(H):
        sheet += bytes((*((232, 238, 241) if y < 310 else (32, 34, 37)), 255)) * W
    def put(n, x0, y0, z=1):
        for y in range(n * z):
            for x in range(n * z):
                p = made[n][(y // z * n + x // z) * 4:][:4]
                q = ((y0 + y) * W + x0 + x) * 4
                for k in range(3):
                    sheet[q + k] = round(sheet[q + k] + (p[k] - sheet[q + k]) * p[3] / 255)
    for oy in (0, 310):
        put(256, 24, oy + 27)
        x = 310
        for n in (16, 20, 24, 32, 48, 64):
            put(n, x, oy + 40)
            x += n + 20
        x = 310
        for n in (16, 24, 32):
            put(n, x, oy + 140, 4)
            x += n * 4 + 24
    open(sys.argv[1], 'wb').write(png(W, H, bytes(sheet)))
