// Pure drawing logic, no Shell imports, so `gjs -m gnome-extension/test.js` can run it.
// The Qt overlay (crates/ui/Overlay.qml) draws the same shapes the same way.
export const MAX_SHAPES = 4;
export const MAX_LABEL = 80;
export const MAX_MS = 60000;
const LIMIT = 100000;

export const STROKE = [1, 0.3, 0.27];
export const FILL = [1, 0.84, 0.23, 0.35];
export const LABEL_BACKGROUND = [0.09, 0.11, 0.15, 0.92];
const LINE = 4;
const GROW = 6;
const HEAD = 18;
const FONT = 22;
const LABEL_PAD = 10;

const int = n => Number.isInteger(n) && Math.abs(n) <= LIMIT;

/** The shapes of a JSON drawing, or a thrown Error: the extension draws only what passes here. */
export function parse(json) {
    const shapes = JSON.parse(json);
    if (!Array.isArray(shapes) || shapes.length < 1 || shapes.length > MAX_SHAPES)
        throw new Error(`1 to ${MAX_SHAPES} shapes`);
    for (const s of shapes) {
        const ok = {
            pointer: () => int(s.x) && int(s.y) && (s.pressed === undefined || typeof s.pressed === 'boolean'),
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

/** The union of what the shapes cover, as [x, y, width, height]. `measure(text)` is the label's text width. */
export function bounds(shapes, measure) {
    let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
    const add = (x, y, w, h) => {
        [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x + w), Math.max(y1, y + h)];
    };
    const reach = GROW + LINE;
    for (const s of shapes) {
        if (s.kind === 'pointer')
            add(s.x - 5, s.y - 5, 28, 28);
        else if (s.kind === 'circle')
            add(s.x - reach, s.y - reach, s.w + 2 * reach, s.h + 2 * reach);
        else if (s.kind === 'highlight')
            add(s.x, s.y, s.w, s.h);
        else if (s.kind === 'arrow')
            add(Math.min(s.x, s.tx) - HEAD, Math.min(s.y, s.ty) - HEAD,
                Math.abs(s.x - s.tx) + 2 * HEAD, Math.abs(s.y - s.ty) + 2 * HEAD);
        else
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

/** Draw into a cairo context whose origin is the top-left corner `origin` of the global desktop. */
export function paint(cr, shapes, [ox, oy], icon) {
    cr.setLineWidth(LINE);
    cr.setLineCap(1); // ROUND
    for (const s of shapes) {
        const [x, y] = [s.x - ox, s.y - oy];
        if (s.kind === 'pointer') {
            cr.save();
            if (s.pressed) {
                cr.translate(x, y);
                cr.scale(0.82, 0.82);
                cr.translate(-5, -5);
            } else {
                cr.translate(x - 5, y - 5);
            }
            cr.scale(0.5, 0.5);
            cr.setSourceSurface(icon, 0, 0);
            cr.paint();
            cr.restore();
        } else if (s.kind === 'circle') {
            cr.save();
            cr.translate(x + s.w / 2, y + s.h / 2);
            cr.scale(s.w / 2 + GROW, s.h / 2 + GROW);
            cr.arc(0, 0, 1, 0, 2 * Math.PI);
            cr.restore();
            cr.setSourceRGBA(...STROKE, 1);
            cr.stroke();
        } else if (s.kind === 'highlight') {
            cr.rectangle(x, y, s.w, s.h);
            cr.setSourceRGBA(...FILL);
            cr.fill();
        } else if (s.kind === 'arrow') {
            const [tx, ty] = [s.tx - ox, s.ty - oy];
            const angle = Math.atan2(ty - y, tx - x);
            cr.setSourceRGBA(...STROKE, 1);
            cr.moveTo(x, y);
            cr.lineTo(tx, ty);
            for (const side of [-1, 1]) {
                cr.moveTo(tx, ty);
                cr.lineTo(tx - HEAD * Math.cos(angle + side * 0.5), ty - HEAD * Math.sin(angle + side * 0.5));
            }
            cr.stroke();
        } else {
            cr.selectFontFace('Sans', 0, 1);
            cr.setFontSize(FONT);
            const width = cr.textExtents(s.text).width;
            cr.rectangle(x, y, width + 2 * LABEL_PAD, FONT + 2 * LABEL_PAD);
            cr.setSourceRGBA(...LABEL_BACKGROUND);
            cr.fill();
            cr.setSourceRGBA(1, 1, 1, 1);
            cr.moveTo(x + LABEL_PAD, y + LABEL_PAD + FONT * 0.8);
            cr.showText(s.text);
        }
    }
}
