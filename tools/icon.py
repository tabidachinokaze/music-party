"""出程序图标：python tools/icon.py。要先 pip install pillow，从 assets/icon-source.png 写出 assets/icon.ico 和 assets/icon.png。

两只猫共戴一副耳机。32 像素以下把猫脸放大一圈、铺满画布再锐化，不然表情会糊掉。"""
import io, struct
from pathlib import Path
from PIL import Image, ImageFilter

HOME = Path(__file__).resolve().parent.parent / 'assets'
SOURCE = Image.open(HOME / 'icon-source.png').convert('RGBA')
FACE, SHAPE = SOURCE.convert('RGB'), SOURCE.getchannel('A')

def draw(size):
    small = size <= 32
    # 1.02 只为裁掉圆角边上半透明的那一圈
    zoom, down = (1.12, 13) if small else (1.02, 0)
    n = SOURCE.width
    half, x, y = n / zoom / 2, n / 2, n / 2 + down
    # 大图四边留一点空，和系统里其他图标一样大
    side = size if small else round(size * 0.96 / 2) * 2
    face = FACE.resize((side, side), Image.LANCZOS, box=(x - half, y - half, x + half, y + half))
    if small:
        face = face.filter(ImageFilter.UnsharpMask(0.8, 60, 0))
    face.putalpha(SHAPE.resize((side, side), Image.LANCZOS))
    out = Image.new('RGBA', (size, size))
    out.paste(face, ((size - side) // 2, (size - side) // 2))
    return out

def png(im):
    b = io.BytesIO()
    im.save(b, 'PNG', optimize=True)
    return b.getvalue()

def bmp(im):
    """小尺寸用位图格式，资源管理器和托盘都认"""
    n = im.width
    rows = im.transpose(Image.FLIP_TOP_BOTTOM).tobytes('raw', 'BGRA')
    mask = bytes((n + 31) // 32 * 4 * n)
    return struct.pack('<IiiHHIIiiII', 40, n, n * 2, 1, 32, 0, len(rows) + len(mask), 0, 0, 0, 0) + rows + mask

sizes = [16, 20, 24, 32, 40, 48, 64, 256]
data = [png(draw(n)) if n == 256 else bmp(draw(n)) for n in sizes]
at, head = 6 + 16 * len(sizes), b''
for n, d in zip(sizes, data):
    head += struct.pack('<BBBBHHII', n % 256, n % 256, 0, 0, 1, 32, len(d), at)
    at += len(d)
(HOME / 'icon.ico').write_bytes(struct.pack('<HHH', 0, 1, len(sizes)) + head + b''.join(data))
(HOME / 'icon.png').write_bytes(png(draw(256)))
