// Pure drawing logic, no Shell imports, so `gjs -m gnome-extension/test.js` can run it.
// The Qt overlay (crates/ui/Overlay.qml) draws the same shapes and the same pointer the same way.
export const MAX_SHAPES = 4;
export const MAX_LABEL = 80;
export const MAX_MS = 60000;
const LIMIT = 100000;

export const STROKE = [1, 0.48, 0.24];
export const LABEL_BACKGROUND = [0.03, 0.03, 0.045, 0.94];
/** How long a drawing takes to draw itself, in ms. */
export const DRAW_MS = 480;
const LINE = 4;
const GLOW = 12;
const HEAD = 18;
const FONT = 22;
const LABEL_PAD = 10;

/** What Highdive's own pointer and its click ring can cover, from the tip: overlay::POINTER_BOX. */
export const POINTER_BOX = [-24, -24, 56, 58];
/** The click ring takes this long to grow and fade, in ms. */
export const RING_MS = 320;
/** A glide longer than this one is the real pointer's own, which eases both ends. */
export const GLIDE_MS = 180;
// Tip first: the body leans out to the right of a system arrow, which stays on top.
const ARROW = [[0, 0], [22, 9], [12.5, 12.5], [9, 22]];

/** Highdive's own pointer with its tip at [x, y]; `ring` is how far the click ring has grown, 1 for none. */
export function paintPointer(cr, [x, y], ring = 1) {
    cr.setLineJoin(1); // ROUND
    if (ring < 1) {
        cr.newSubPath();
        cr.arc(x, y, 6 + 15 * ring, 0, 2 * Math.PI);
        cr.setLineWidth(4.5);
        cr.setSourceRGBA(1, 1, 1, 0.8 * (1 - ring));
        cr.strokePreserve();
        cr.setLineWidth(2.5);
        cr.setSourceRGBA(...STROKE, 1 - ring * ring);
        cr.stroke();
    }
    const trace = dy => {
        ARROW.forEach(([px, py], i) => cr[i ? 'lineTo' : 'moveTo'](x + px, y + py + dy));
        cr.closePath();
    };
    // A soft shadow out of a few faint strokes.
    for (const spread of [9, 7, 5]) {
        trace(2);
        cr.setLineWidth(spread);
        cr.setSourceRGBA(0, 0, 0, 0.09);
        cr.stroke();
    }
    trace(0);
    cr.setLineWidth(3.2);
    cr.setSourceRGBA(1, 0.957, 0.925, 1);
    cr.strokePreserve();
    cr.setSourceRGBA(...STROKE, 1);
    cr.fill();
}

const int = n => Number.isInteger(n) && Math.abs(n) <= LIMIT;

/** The shapes of a JSON drawing, or a thrown Error: the extension draws only what passes here. */
export function parse(json) {
    const shapes = JSON.parse(json);
    if (!Array.isArray(shapes) || shapes.length < 1 || shapes.length > MAX_SHAPES)
        throw new Error(`1 to ${MAX_SHAPES} shapes`);
    for (const s of shapes) {
        const ok = {
            circle: () => ['x', 'y', 'w', 'h'].every(k => int(s[k])) && s.w > 0 && s.h > 0,
            highlight: () => ['x', 'y', 'w', 'h'].every(k => int(s[k])) && s.w > 0 && s.h > 0,
            arrow: () => ['x', 'y', 'tx', 'ty'].every(k => int(s[k])),
            text: () => int(s.x) && int(s.y) && typeof s.text === 'string' && s.text.trim() !== '' &&
                [...s.text].length <= MAX_LABEL && !/[\u0000-\u001f\u007f]/.test(s.text),
        }[s?.kind];
        if (!ok?.())
            throw new Error('bad shape');
    }
    return shapes;
}

/** A time to live in ms: at least one tick, never longer than a minute. */
export const lifetime = ms => Math.min(Math.max(Math.trunc(ms) || 0, 1), MAX_MS);

/** A number from 0 to 1 that is always the same for one shape: no two hands draw alike, and no frame differs. */
const seed = s => (((s.x * 7 + s.y * 13) % 97) + 97) % 97 / 97;

/** The curve of a circle or an arrow as a hand would draw it, u from 0 to 1: [x, y]. */
export function at(s, u) {
    if (s.kind === 'circle') {
        const g = -2.35 + u * 6.95, k = seed(s);
        const w = 1 + 0.055 * (u - 0.45) + 0.018 * Math.sin(g * 2 + k * 9) + 0.012 * Math.sin(g * 3 + k * 4);
        return [s.x + s.w / 2 + Math.cos(g + 0.08) * (s.w / 2 + 14) * w, s.y + s.h / 2 + Math.sin(g) * (s.h / 2 + 12) * w];
    }
    // Bent like a wrist does, and exactly at its tip in the end.
    const bx = (s.x + s.tx) / 2 + (s.ty - s.y) * 0.24, by = (s.y + s.ty) / 2 - (s.tx - s.x) * 0.24, v = 1 - u;
    return [v * v * s.x + 2 * v * u * bx + u * u * s.tx, v * v * s.y + 2 * v * u * by + u * u * s.ty];
}

/** The union of what the shapes cover, as [x, y, width, height]. `measure(text)` is the label's text width. */
export function bounds(shapes, measure) {
    let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
    const add = (x, y, w, h) => {
        [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x + w), Math.max(y1, y + h)];
    };
    for (const s of shapes) {
        if (s.kind === 'circle') {
            const [rx, ry] = [Math.ceil(23 + s.w * 0.035), Math.ceil(21 + s.h * 0.035)];
            add(s.x - rx, s.y - ry, s.w + 2 * rx, s.h + 2 * ry);
        }
        else if (s.kind === 'highlight')
            add(s.x - 5, s.y - 2, s.w + 10, s.h + 4);
        else if (s.kind === 'arrow') {
            const pad = HEAD + Math.ceil(0.12 * Math.hypot(s.x - s.tx, s.y - s.ty));
            add(Math.min(s.x, s.tx) - pad, Math.min(s.y, s.ty) - pad,
                Math.abs(s.x - s.tx) + 2 * pad, Math.abs(s.y - s.ty) + 2 * pad);
        } else
            add(s.x, s.y, Math.ceil(measure(s.text)) + 2 * LABEL_PAD, FONT + 2 * LABEL_PAD);
    }
    return [x0, y0, x1 - x0, y1 - y0];
}

/** `rect` cut to a stage of [width, height], or null when none of it is on the stage: an actor never exceeds the screen. */
export function clip([x, y, w, h], [width, height]) {
    const [x0, y0, x1, y1] = [Math.max(x, 0), Math.max(y, 0), Math.min(x + w, width), Math.min(y + h, height)];
    return x1 > x0 && y1 > y0 ? [x0, y0, x1 - x0, y1 - y0] : null;
}

/**
 * Put the drawing on the Shell's chrome. The Shell adds the actor to its stage before it checks the
 * options, so a refusal would leave the actor on screen with nothing to take it down: on failure
 * the actor is destroyed here. Only options every Shell accepts: Shell 50 refuses any it does not
 * know (it dropped `affectsInputRegion`), and a non-reactive actor lets clicks through anyway.
 */
export function place(layoutManager, actor) {
    try {
        layoutManager.addChrome(actor, {trackFullscreen: false, affectsStruts: false});
    } catch (e) {
        actor.destroy();
        throw e;
    }
}

/** Draw into a cairo context whose origin is the top-left corner `origin` of the global desktop; `grow` is how much is drawn yet, 0 to 1. */
export function paint(cr, shapes, [ox, oy], grow = 1) {
    cr.setLineCap(1); // ROUND
    cr.setLineJoin(1);
    for (const s of shapes) {
        const [x, y] = [s.x - ox, s.y - oy];
        if (s.kind === 'circle' || s.kind === 'arrow') {
            const point = u => { const [px, py] = at(s, u); return [px - ox, py - oy]; };
            const steps = Math.max(1, Math.round(64 * grow));
            // A soft glow first: it keeps the line readable on any background.
            cr.moveTo(...point(0));
            for (let i = 1; i <= steps; i++)
                cr.lineTo(...point(i / 64));
            cr.setLineWidth(GLOW);
            cr.setSourceRGBA(...STROKE, 0.2);
            cr.stroke();
            cr.setSourceRGBA(...STROKE, 1);
            // Pressure: light at the start, full in the middle, lifted at the end.
            for (let i = 1; i <= steps; i++) {
                const u = i / 64;
                cr.setLineWidth(LINE * (0.5 + 0.5 * Math.min(1, u * 4) * (u > 0.72 ? 1.4 - u * 0.55 : 1)));
                cr.moveTo(...point((i - 1) / 64));
                cr.lineTo(...point(u));
                cr.stroke();
            }
            if (s.kind === 'arrow' && grow === 1) {
                const [tx, ty] = point(1), [nx, ny] = point(0.9);
                const angle = Math.atan2(ty - ny, tx - nx);
                cr.setLineWidth(LINE);
                for (const side of [-1, 1]) {
                    cr.moveTo(tx, ty);
                    cr.lineTo(tx - HEAD * Math.cos(angle + side * 0.5), ty - HEAD * Math.sin(angle + side * 0.5));
                }
                cr.stroke();
            }
        } else if (s.kind === 'highlight') {
            cr.rectangle(x - 5, y - 2, (s.w + 10) * grow, s.h + 4);
            cr.setSourceRGBA(...STROKE, 0.34);
            cr.fill();
        } else {
            cr.selectFontFace('Sans', 0, 1);
            cr.setFontSize(FONT);
            const [w, h, r] = [cr.textExtents(s.text).width + 2 * LABEL_PAD, FONT + 2 * LABEL_PAD, 14];
            for (const [cx, cy, a] of [[x + w - r, y + r, -1], [x + w - r, y + h - r, 0], [x + r, y + h - r, 1], [x + r, y + r, 2]])
                cr.arc(cx, cy, r, a * Math.PI / 2, (a + 1) * Math.PI / 2);
            cr.closePath();
            cr.setSourceRGBA(...LABEL_BACKGROUND.slice(0, 3), LABEL_BACKGROUND[3] * grow);
            cr.fill();
            cr.setSourceRGBA(1, 1, 1, grow);
            cr.moveTo(x + LABEL_PAD, y + LABEL_PAD + FONT * 0.8);
            cr.showText(s.text);
        }
    }
}
