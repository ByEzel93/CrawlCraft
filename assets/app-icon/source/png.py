import struct, zlib, sys

def load(path):
    data = open(path, 'rb').read()
    assert data[:8] == b'\x89PNG\r\n\x1a\n'
    pos = 8; idat = b''; w = h = 0; ct = 0
    while pos < len(data):
        ln, = struct.unpack('>I', data[pos:pos+4]); typ = data[pos+4:pos+8]
        body = data[pos+8:pos+8+ln]; pos += 12 + ln
        if typ == b'IHDR':
            w, h, bd, ct, _, _, _ = struct.unpack('>IIBBBBB', body)
        elif typ == b'IDAT':
            idat += body
    bpp = {2: 3, 6: 4}[ct]
    raw = zlib.decompress(idat)
    stride = w * bpp
    rows = []; prev = bytearray(stride); i = 0
    for y in range(h):
        f = raw[i]; i += 1
        line = bytearray(raw[i:i+stride]); i += stride
        if f == 1:
            for x in range(bpp, stride): line[x] = (line[x] + line[x-bpp]) & 255
        elif f == 2:
            for x in range(stride): line[x] = (line[x] + prev[x]) & 255
        elif f == 3:
            for x in range(stride):
                a = line[x-bpp] if x >= bpp else 0
                line[x] = (line[x] + ((a + prev[x]) >> 1)) & 255
        elif f == 4:
            for x in range(stride):
                a = line[x-bpp] if x >= bpp else 0; b = prev[x]; c = prev[x-bpp] if x >= bpp else 0
                p = a + b - c; pa = abs(p-a); pb = abs(p-b); pc = abs(p-c)
                pr = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                line[x] = (line[x] + pr) & 255
        rows.append(bytes(line)); prev = line
    return w, h, bpp, rows

class Img:
    def __init__(self, path):
        self.w, self.h, self.bpp, self.rows = load(path)
    def px(self, x, y):
        r = self.rows[y]; o = x * self.bpp
        return '#%02x%02x%02x' % (r[o], r[o+1], r[o+2])
    def col(self, x, y0=0, y1=None):
        """runs of colour down a column: (start,end,colour)"""
        y1 = y1 or self.h; out = []; cur = None; s = y0
        for y in range(y0, y1):
            c = self.px(x, y)
            if c != cur:
                if cur is not None: out.append((s, y-1, cur))
                cur = c; s = y
        out.append((s, y1-1, cur)); return out
    def row(self, y, x0=0, x1=None):
        x1 = x1 or self.w; out = []; cur = None; s = x0
        for x in range(x0, x1):
            c = self.px(x, y)
            if c != cur:
                if cur is not None: out.append((s, x-1, cur))
                cur = c; s = x
        out.append((s, x1-1, cur)); return out

if __name__ == '__main__':
    im = Img(sys.argv[1]); mode = sys.argv[2]; a = [int(v) for v in sys.argv[3:]]
    runs = im.col(*a) if mode == 'col' else im.row(*a)
    for s, e, c in runs:
        if e - s + 1 >= (2 if len(runs) > 80 else 1): print(s, e, e-s+1, c)

def crop(src, dst, x, y, w, h, scale=1):
    im = Img(src); out = bytearray()
    for yy in range(y, y+h):
        r = im.rows[yy]; line = bytearray()
        for xx in range(x, x+w):
            o = xx*im.bpp; px = r[o:o+3]
            line += px * scale
        for _ in range(scale): out += b'\x00' + line
    def chunk(t, b): return struct.pack('>I', len(b)) + t + b + struct.pack('>I', zlib.crc32(t+b) & 0xffffffff)
    png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w*scale, h*scale, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(bytes(out))) + chunk(b'IEND', b'')
    open(dst, 'wb').write(png)
