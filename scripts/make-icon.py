"""Draws the program icon from polygon lists: SVG, PNG preview sheet and ICO.

Needs Pillow. Usage, from the repository root:
    python scripts/make-icon.py all assets/icon
The preview sheet it also writes there is not versioned.
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw

BOX = 48.0
LIGHT = ("#FF8A3D", "#F04E0A", (8, 4), (34, 46))
DARK = ("#D8430A", "#8F2600", (4, 4), (20, 44))


def octagon(cx, cy, half, chamfer):
    lo_x, hi_x, lo_y, hi_y = cx - half, cx + half, cy - half, cy + half
    return [(lo_x + chamfer, lo_y), (hi_x - chamfer, lo_y), (hi_x, lo_y + chamfer),
            (hi_x, hi_y - chamfer), (hi_x - chamfer, hi_y), (lo_x + chamfer, hi_y),
            (lo_x, hi_y - chamfer), (lo_x, lo_y + chamfer)]


def emblem():
    """Faceted body with a cut-out ring and a pierced centre, a stem up, a
    stem to the left and a detached stud between them. The left side of the
    body and the left stem are the folded, darker part."""
    cx = cy = 27.0
    outer = octagon(cx, cy, 17, 7)
    groove = octagon(cx, cy, 10.6, 4.4)
    fold = [outer[7], groove[7], groove[6], groove[5], outer[5], outer[6]]
    up = [(24.4, 4.2), (25.6, 3.0), (28.4, 3.0), (29.6, 4.2), (29.6, 11.0), (24.4, 11.0)]
    left = [(y, x) for x, y in up]
    return [
        (LIGHT, outer, [groove]),
        (DARK, fold, []),
        (LIGHT, octagon(cx, cy, 6.6, 2.7), [octagon(cx, cy, 2.3, 0.95)]),
        (LIGHT, up, []),
        (DARK, left, []),
        (LIGHT, octagon(10.2, 10.2, 3.5, 1.45), []),
    ]


VARIANTS = {"OmniVolume": emblem}


def rgb(code):
    return tuple(int(code[i:i + 2], 16) for i in (1, 3, 5))


def gradient(size, paint):
    start, end, (x1, y1), (x2, y2) = paint
    k = size / BOX
    a, b = rgb(start), rgb(end)
    dx, dy = (x2 - x1) * k, (y2 - y1) * k
    length = dx * dx + dy * dy
    image = Image.new("RGB", (size, size))
    pixels = image.load()
    for y in range(size):
        for x in range(size):
            t = ((x - x1 * k) * dx + (y - y1 * k) * dy) / length
            t = min(1.0, max(0.0, t))
            pixels[x, y] = tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))
    return image


def render(shapes, size, oversample=4):
    big = size * oversample
    k = big / BOX
    canvas = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    cache = {}
    for paint, outer, holes in shapes:
        mask = Image.new("L", (big, big), 0)
        draw = ImageDraw.Draw(mask)
        draw.polygon([(x * k, y * k) for x, y in outer], fill=255)
        for hole in holes:
            draw.polygon([(x * k, y * k) for x, y in hole], fill=0)
        if paint not in cache:
            cache[paint] = gradient(big, paint)
        canvas.paste(cache[paint], (0, 0), mask)
    return canvas.resize((size, size), Image.LANCZOS)


def path(points):
    return "M" + "L".join(f"{x:.2f} {y:.2f}" for x, y in points) + "Z"


def svg(shapes):
    paints = []
    body = []
    for paint, outer, holes in shapes:
        if paint not in paints:
            paints.append(paint)
        d = path(outer) + "".join(path(hole) for hole in holes)
        body.append(f'<path fill="url(#g{paints.index(paint)})" fill-rule="evenodd" d="{d}"/>')
    defs = []
    for index, (start, end, (x1, y1), (x2, y2)) in enumerate(paints):
        defs.append(
            f'<linearGradient id="g{index}" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" '
            f'gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="{start}"/>'
            f'<stop offset="1" stop-color="{end}"/></linearGradient>')
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48">\n<defs>\n'
            + "\n".join(defs) + "\n</defs>\n" + "\n".join(body) + "\n</svg>\n")


def sheet(shapes):
    """Preview: the icon at several sizes, on a dark and on a light strip."""
    sizes = [128, 48, 32, 24, 16]
    width = sum(sizes) + 16 * (len(sizes) + 1)
    image = Image.new("RGBA", (width, 2 * 160), (0, 0, 0, 255))
    for row, back in enumerate([(32, 32, 36, 255), (240, 240, 243, 255)]):
        image.paste(back, (0, row * 160, width, row * 160 + 160))
        x = 16
        for size in sizes:
            icon = render(shapes, size)
            image.alpha_composite(icon, (x, row * 160 + (160 - size) // 2))
            x += size + 16
    return image


def main():
    which, out = sys.argv[1], Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    for name, build in VARIANTS.items():
        if which not in ("all", name):
            continue
        shapes = build()
        (out / f"{name}.svg").write_text(svg(shapes), encoding="utf-8", newline="\n")
        sheet(shapes).save(out / f"{name}-preview.png")
        render(shapes, 256).save(out / f"{name}.ico", format="ICO",
                                 sizes=[(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 256)])


main()
