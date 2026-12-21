"""Private, stdin-only PDF renderer. All user strings are literal text."""
import io
import re
import subprocess
import sys

try:
    import cairo
    import gi
    gi.require_version("Pango", "1.0")
    gi.require_version("PangoCairo", "1.0")
    from gi.repository import Pango, PangoCairo
    gi.require_foreign("cairo")
except (ImportError, ValueError):
    sys.exit(2)

width, height, margin = 595, 842, 42
area = width - 2 * margin
output = io.BytesIO()
surface = cairo.PDFSurface(output, width, height)
ctx = cairo.Context(surface)
ink, accent = (0.10, 0.17, 0.24), (0.02, 0.31, 0.34)
y, page = margin, 1


def layout(text, size, space, bold=False):
    item = PangoCairo.create_layout(ctx)
    item.set_width(int(space * Pango.SCALE))
    item.set_wrap(Pango.WrapMode.WORD_CHAR)
    font = Pango.FontDescription.from_string("Sans Bold" if bold else "Sans")
    font.set_absolute_size(size * Pango.SCALE)
    item.set_font_description(font)
    item.set_text(text, -1)
    if item.get_unknown_glyphs_count():
        sys.exit(5)
    if item.get_pixel_size()[0] > space + 1:
        sys.exit(3)
    return item


def draw(item, x, top, color=ink):
    ctx.move_to(x, top)
    ctx.set_source_rgb(*color)
    PangoCairo.show_layout(ctx, item)


def finish():
    global y, page
    draw(layout(str(page), 9, 36), width - margin - 30, height - 31, accent)
    ctx.show_page()
    page += 1
    y = margin


def reserve(amount):
    if amount > height - 2 * margin or page > 50:
        sys.exit(3)
    if y + amount > height - margin:
        finish()
        if page > 50:
            sys.exit(3)


# Defer headings until the actual first block (or table header and row) is measured.
headings = []


def start_block(first):
    global y
    reserve(sum(h + 8 for _, h in headings) + first)
    for item, h in headings:
        draw(item, margin, y, accent)
        y += h + 8
    headings.clear()


def paragraph(item, h):
    global y
    if h + sum(n + 8 for _, n in headings) <= height - 2 * margin:
        start_block(h)
        draw(item, margin, y)
        y += h + 9
        return

    # Break oversized paragraphs at shaped lines, leaving at least two at either end.
    lines = []
    it = item.get_iter()
    while True:
        top, bottom = it.get_line_yrange()
        lines.append((it.get_line_readonly(), it.get_line_extents()[1].x / Pango.SCALE,
                      (it.get_baseline() - top) / Pango.SCALE, (bottom - top) / Pango.SCALE))
        if not it.next_line():
            break
    start_block(sum(line[3] for line in lines[:2]))
    for i, (line, x, baseline, size) in enumerate(lines):
        reserve(size + (lines[-1][3] if i == len(lines) - 2 else 0))
        ctx.move_to(margin + x, y + baseline)
        ctx.set_source_rgb(*ink)
        PangoCairo.show_layout_line(ctx, line)
        y += size
    y += 9


def table(rows):
    global y
    cols = len(rows[0])
    if not 2 <= cols <= 6 or any(len(row) != cols for row in rows):
        sys.exit(3)
    cell = area / cols

    def render(row, header):
        cells = [layout(s, 9.5, cell - 14, header) for s in row]
        return cells, max(t.get_pixel_size()[1] for t in cells) + 14

    def paint(row, color, text_color):
        global y
        cells, h = row
        ctx.set_source_rgb(*color)
        ctx.rectangle(margin, y, area, h)
        ctx.fill()
        for col, item in enumerate(cells):
            draw(item, margin + col * cell + 7, y + 7, text_color)
        y += h

    header = render(rows[0], True)
    for i, row in enumerate(rows[1:]):
        item = render(row, False)
        if i == 0 or y + item[1] > height - margin:
            start_block(header[1] + item[1])
            paint(header, accent, (1, 1, 1))
        paint(item, (0.92, 0.96, 0.96) if i % 2 == 0 else (0.97, 0.98, 0.98), ink)
    y += 12


lines = sys.stdin.buffer.read().decode("utf-8").splitlines()
i = 0
while i < len(lines):
    line = lines[i].strip()
    i += 1
    if not line:
        continue
    if line.startswith("|") and line.endswith("|"):
        rows = [line[1:-1].split("|")]
        while i < len(lines) and lines[i].strip().startswith("|") and lines[i].strip().endswith("|"):
            rows.append(lines[i].strip()[1:-1].split("|"))
            i += 1
        if len(rows) > 1 and all(re.fullmatch(r":?-{2,}:?", c.strip()) for c in rows[1]):
            del rows[1]
        if len(rows) < 2:
            sys.exit(3)
        table([[s.strip() for s in row] for row in rows])
        continue
    heading = re.match(r"^(#{1,3})\s+(.+)", line)
    if heading:
        line = heading[2]
    elif line.startswith("- "):
        line = "• " + line[2:]
    size = [11, 23, 16, 13][len(heading[1]) if heading else 0]
    item = layout(line, size, area, bool(heading))
    h = item.get_pixel_size()[1]
    if heading:
        headings.append((item, h))
    else:
        paragraph(item, h)

if headings:
    start_block(0)
finish()
surface.finish()
data = output.getvalue()
try:
    check = subprocess.run(["pdftotext", "-layout", "-", "-"], input=data,
                           stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=5, check=True)
except FileNotFoundError:
    sys.exit(2)
pages = check.stdout.rstrip(b"\f").split(b"\f")
if len(pages) != page - 1 or len(data) > 16 * 1024 * 1024:
    sys.exit(4)
if any(body.strip() in (b"", str(n).encode()) for n, body in enumerate(pages, 1)):
    sys.exit(4)
sys.stdout.buffer.write(data)
