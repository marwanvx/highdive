#version 440
// The body and all light on it, from one distance field: black glass, the drop, the voice, the runner.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float clock;
    float voice;
    float low;
    float mid;
    float high;
    float runner;
    float flash;
    float press;
    float apart;
    vec2 area;
    vec4 body;    // x y w h
    vec4 drop;    // x y r, and the body's corner radius
    vec4 tone;
    vec4 under;   // colour of the app below
};
float box(vec2 p, vec2 h, float r) { vec2 q = abs(p) - h + r; return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r; }
float melt(float a, float b, float k) { float h = max(k - abs(a - b), 0.0) / k; return min(a, b) - h * h * h * k / 6.0; }
float R() { return min(body.w * 0.5, drop.w); }
float shape(vec2 p) {
    float d = box(p - body.xy - body.zw * 0.5, body.zw * 0.5, R());
    if (apart > 0.01) d = melt(d, length(p - drop.xy) - drop.z, mix(30.0, 1.0, smoothstep(0.45, 0.95, apart)));
    return d;
}
// Distance along the body's edge, clockwise from the top left, and its whole length.
vec2 along(vec2 p) {
    float r = R(); vec2 h = body.zw * 0.5, b = h - r, q = p - body.xy - h, d = q - clamp(q, -b, b);
    float Q = 1.5707963 * r, W = 2.0 * b.x, H = 2.0 * b.y, all = 2.0 * (W + H) + 4.0 * Q, s;
    if (q.x > b.x && q.y < -b.y) s = W + atan(d.x, -d.y) * r;
    else if (q.x > b.x && q.y > b.y) s = W + Q + H + atan(d.y, d.x) * r;
    else if (q.x < -b.x && q.y > b.y) s = 2.0 * W + 2.0 * Q + H + atan(-d.x, d.y) * r;
    else if (q.x < -b.x && q.y < -b.y) s = 2.0 * W + 3.0 * Q + 2.0 * H + atan(-d.y, -d.x) * r;
    else if (h.y - abs(q.y) <= h.x - abs(q.x)) s = q.y < 0.0 ? q.x + b.x : W + 2.0 * Q + H + b.x - q.x;
    else s = q.x > 0.0 ? W + Q + q.y + b.y : 2.0 * W + 3.0 * Q + H + b.y - q.y;
    return vec2(s, all);
}
// The horizon: deep blue, ice, white, ember.
vec3 horizon(float x) {
    vec3 a = vec3(0.13, 0.32, 1.0), b = vec3(0.30, 0.72, 1.0), c = vec3(0.95, 0.96, 1.0), d = vec3(1.0, 0.58, 0.36), e = vec3(1.0, 0.27, 0.24);
    x = clamp(x, 0.0, 1.0) * 4.0;
    return x < 1.0 ? mix(a, b, x) : x < 2.0 ? mix(b, c, x - 1.0) : x < 3.0 ? mix(c, d, x - 2.0) : mix(d, e, x - 3.0);
}
float noise(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
    vec2 p = qt_TexCoord0 * area;
    float d = shape(p), t = clock;
    float inside = clamp(0.5 - d, 0.0, 1.0);
    vec2 uv = (p - body.xy) / body.zw;
    float foot = body.y + body.w;

    // How high the voice stands here: low sounds lift the middle, high ones flicker at the sides.
    float x = uv.x * 2.0 - 1.0, hill = exp(-x * x * 2.2);
    float lift = voice * (0.10 + 0.95 * low * hill + 0.55 * mid * (0.5 + 0.5 * sin(x * 7.0 - t * 3.0)) * exp(-x * x * 1.2)
                          + 0.45 * high * (0.5 + 0.5 * sin(x * 23.0 + t * 13.0)) * smoothstep(0.1, 0.8, abs(x)));
    float hue = 0.5 + x * 0.52 + 0.06 * sin(t * 0.7);

    // Outside: shadow, and what light spills under the body. The window is only a little larger than the
    // body (6 above, 14 beside, 18 below): all of it follows the body's own shape and is gone 11 px from
    // the lowered body, so no straight window edge ever shows.
    float near = clamp(1.0 - max(shape(p - vec2(0.0, 5.0)), 0.0) / 11.0, 0.0, 1.0);
    vec4 o = vec4(0.0, 0.0, 0.0, 0.34 * near * near * smoothstep(-6.0, 6.0, d + 6.0));
    vec3 spill = horizon(hue) * lift * exp(-max(d, 0.0) / 13.0) * smoothstep(body.y + 8.0, foot + 12.0, p.y) * smoothstep(1.3, 0.5, abs(x)) * 0.6;
    spill += tone.rgb * flash * exp(-max(d, 0.0) / 14.0) * 0.45;
    spill *= near;
    o.rgb += spill; o.a = max(o.a, max(spill.r, max(spill.g, spill.b)) * 0.5);

    // Inside: black, a breath of the app below, then only light.
    vec3 c = vec3(0.026, 0.029, 0.038) + under.rgb * 0.085 * (1.0 - 0.55 * uv.y);
    float h = foot - p.y;
    c += horizon(hue) * (lift * 1.15 * exp(-h / (3.0 + 15.0 * lift)) + 0.22 * lift * exp(-h / 24.0));

    // The runner: one light going round the edge, and the glass near it.
    vec2 s = along(p);
    float back = fract((t * 270.0 - s.x) / s.y) * s.y, tail = max(0.0, 1.0 - back / min(150.0, s.y * 0.45));
    float ahead = s.y - back;   // the light also reaches a little in front of itself
    float body_ = box(p - body.xy - body.zw * 0.5, body.zw * 0.5, R());
    vec3 hot = mix(tone.rgb, vec3(1.0), pow(tail, 5.0));
    float run = runner * max(tail * tail * smoothstep(0.0, 3.0, back), exp(-ahead / 2.0));
    float wide = runner * max(tail * tail, exp(-ahead * ahead / 420.0)) * step(body_, 0.0);
    c += tone.rgb * wide * 0.30 * exp(min(body_, 0.0) / 11.0);

    // The rim, lit from above, with a fainter second line where the glass has thickness.
    vec2 e = vec2(0.7, 0.0);
    vec2 n = vec2(shape(p + e.xy) - shape(p - e.xy), shape(p + e.yx) - shape(p - e.yx));
    n /= max(length(n), 1e-4);
    float top = pow(max(0.0, dot(n, normalize(vec2(-0.45, -1.0)))), 1.6), low_ = pow(max(0.0, dot(n, normalize(vec2(0.5, 1.0)))), 3.0);
    c += vec3(0.80, 0.88, 1.0) * (0.05 + 0.36 * top + 0.13 * low_) * exp(-pow((d + 0.7) / 0.75, 2.0));
    c += vec3(0.75, 0.85, 1.0) * 0.06 * top * exp(-pow((d + 4.2) / 1.7, 2.0));
    c += vec3(1.0) * 0.030 * smoothstep(0.55, 0.0, (p.y - body.y) / (drop.w * 2.0));

    // Done, or Allow: one wave of light across.
    float wave = exp(-pow((uv.x - (1.0 - flash) * 1.35) * body.z / 90.0, 2.0));
    c += tone.rgb * flash * wave * 0.55;
    c += (noise(p + fract(t)) - 0.5) / 190.0;

    vec4 glass = vec4(max(c, 0.0), 1.0);
    o = mix(o, glass, inside);
    float line = run * exp(-pow((body_ + 0.6) / 1.05, 2.0));
    line *= step(length(p - drop.xy) - drop.z, 0.0) > 0.0 && apart > 0.6 ? 0.0 : 1.0;
    o.rgb += hot * line * 1.25; o.a = max(o.a, line);
    o.rgb += tone.rgb * runner * max(tail * tail, exp(-ahead * ahead / 420.0)) * 0.20 * exp(-max(body_, 0.0) / 6.0) * (1.0 - inside) * near;
    fragColor = vec4(min(o.rgb, vec3(1.0)), clamp(o.a, 0.0, 1.0)) * qt_Opacity;
}
