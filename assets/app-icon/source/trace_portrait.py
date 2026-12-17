"""Recomposes the frog as a Crafting Apps portrait and traces it to vector paths.

Two scalar fields over a square crop of the source (greenness for the figure, brightness for the
ink), lightly blurred, are contoured with marching squares at sub-pixel accuracy; only the largest
figure (the frog) is kept. Output: an SVG on the 512 tile, three colours."""
import sys, math
from collections import deque, defaultdict
sys.path.insert(0, '.')
from png import load

INK, PAPER, FIELD = "#0b0b0c", "#efe9dc", "#59ad1e"
X0, Y0, SIZE = int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])   # crop in source pixels
T = 118
w, h, bpp, rows = load(sys.argv[1])

def px(x, y):
    if 0 <= x < w and 0 <= y < h:
        o = x * bpp; r = rows[y]
        return r[o], r[o + 1], r[o + 2]
    return (0x22, 0xc5, 0x5e)  # outside the source: field green

# classification at source resolution, to find the frog component
green = [[False] * w for _ in range(h)]
for y in range(h):
    for x in range(w):
        r, g, b = px(x, y)
        green[y][x] = g > r + 30 and g > b + 30
seen = [[False] * w for _ in range(h)]
best = []
for sy in range(h):
    for sx in range(w):
        if green[sy][sx] or seen[sy][sx]:
            continue
        comp = [(sx, sy)]; seen[sy][sx] = True; q = deque(comp[:])
        while q:
            x, y = q.popleft()
            for nx, ny in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)):
                if 0 <= nx < w and 0 <= ny < h and not green[ny][nx] and not seen[ny][nx]:
                    seen[ny][nx] = True; q.append((nx, ny)); comp.append((nx, ny))
        if len(comp) > len(best):
            best = comp
frog = [[False] * w for _ in range(h)]
for x, y in best:
    frog[y][x] = True

N = SIZE + 2  # grid with a one-pixel outside border
fig = [[-1.0] * N for _ in range(N)]
ink = [[-1.0] * N for _ in range(N)]
for j in range(SIZE):
    for i in range(SIZE):
        x, y = X0 + i, Y0 + j
        r, g, b = px(x, y)
        inside = 0 <= x < w and 0 <= y < h and frog[y][x]
        gm = g - max(r, b)
        # figure: positive inside; near the edge of the kept component use greenness
        fig[j + 1][i + 1] = (30 - gm) / 30 if inside else min(-0.05, (30 - gm) / 30 - 1.0)
        lum = 0.3 * r + 0.59 * g + 0.11 * b
        ink[j + 1][i + 1] = (T - lum) / 60 if inside else -1.0

def blur(f):
    out = [row[:] for row in f]
    for j in range(1, N - 1):
        for i in range(1, N - 1):
            out[j][i] = (4 * f[j][i] + f[j - 1][i] + f[j + 1][i] + f[j][i - 1] + f[j][i + 1]) / 8
    return out

def contours(f):
    """Marching squares: closed loops where f crosses 0 (inside is f > 0)."""
    segs = defaultdict(list)
    def pt(a, b):  # point on the edge between grid nodes a and b
        (x1, y1), (x2, y2) = a, b
        v1, v2 = f[y1][x1], f[y2][x2]
        t = v1 / (v1 - v2)
        return (x1 + (x2 - x1) * t, y1 + (y2 - y1) * t)
    links = {}
    for j in range(N - 1):
        for i in range(N - 1):
            c = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)]
            ins = [f[y][x] > 0 for x, y in c]
            k = sum(1 << n for n in range(4) if ins[n])
            if k in (0, 15):
                continue
            edges = [(c[0], c[1]), (c[1], c[2]), (c[2], c[3]), (c[3], c[0])]
            cross = [e for n, e in enumerate(edges) if ins[n] != ins[(n + 1) % 4]]
            if len(cross) == 2:
                pairs = [(cross[0], cross[1])]
            else:  # saddle: pair by the centre value
                centre = sum(f[y][x] for x, y in c) / 4 > 0
                e = edges
                if (ins[0] and centre) or (not ins[0] and not centre):
                    pairs = [(e[0], e[1]), (e[2], e[3])]
                else:
                    pairs = [(e[3], e[0]), (e[1], e[2])]
            for a, b in pairs:
                ka, kb = tuple(sorted(a)), tuple(sorted(b))
                links.setdefault(ka, []).append(kb)
                links.setdefault(kb, []).append(ka)
    loops = []
    used = set()
    for start in list(links):
        if start in used:
            continue
        loop = [start]; used.add(start); prev = None; cur = start
        while True:
            nxt = [n for n in links[cur] if n != prev and n not in used]
            if not nxt:
                break
            prev, cur = cur, nxt[0]
            used.add(cur); loop.append(cur)
        if len(loop) > 3:
            loops.append([pt(*e) for e in loop])
    return loops

def area(p):
    return sum(p[i][0] * p[i - 1][1] - p[i - 1][0] * p[i][1] for i in range(len(p))) / 2

def simplify(p, eps=0.25):
    out = [p[0]]
    for q in p[1:]:
        if math.hypot(q[0] - out[-1][0], q[1] - out[-1][1]) > eps * 2:
            out.append(q)
    return out

S = 512 / SIZE
def d_of(loops, min_area):
    parts = []
    for lp in loops:
        if abs(area(lp)) < min_area:
            continue
        lp = simplify(lp)
        if len(lp) < 3:
            continue
        parts.append("M" + " ".join(f"{(x - 1) * S:.2f} {(y - 1) * S:.2f}" for x, y in lp) + "Z")
    return "".join(parts)

fig_d = d_of(contours(blur(fig)), 6.0)
ink_d = d_of(contours(blur(ink)), 1.2)
svg = f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">
<defs><clipPath id="t"><rect width="512" height="512" rx="112"/></clipPath></defs>
<g clip-path="url(#t)"><rect width="512" height="512" fill="{FIELD}"/>
<path fill="{PAPER}" fill-rule="evenodd" d="{fig_d}"/>
<path fill="{INK}" fill-rule="evenodd" d="{ink_d}"/>
</g></svg>'''
open(sys.argv[5], "w").write(svg)
print(len(svg) // 1024, "KB")
