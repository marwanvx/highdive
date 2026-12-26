#version 440
// The first start's logo: a ball of light on a dark card, in the units of Welcome.qml's 960 x 540 stage.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float unit;      // pixels in one stage unit
    vec2 orb;
    vec2 squash;
    float radius;
    float lit;       // how far the light has come over the ball
    float drift;     // colours moving
    float ripple;    // size of the ring the landing sends out
    float rippleShown;
};
const vec3 NIGHT = vec3(0.027, 0.031, 0.043);
vec3 hue(float x) {
    x = fract(x);
    vec3 a = vec3(0.03, 0.10, 0.85), b = vec3(0.05, 0.45, 1.0), c = vec3(0.90, 0.97, 1.0), d = vec3(1.0, 0.60, 0.40), e = vec3(0.45, 0.28, 1.0);
    if (x < 0.24) return mix(a, b, smoothstep(0.0, 0.24, x));
    if (x < 0.46) return mix(b, c, smoothstep(0.24, 0.46, x));
    if (x < 0.62) return mix(c, d, smoothstep(0.46, 0.62, x));
    if (x < 0.80) return mix(d, e, smoothstep(0.62, 0.80, x));
    return mix(e, a, smoothstep(0.80, 1.0, x));
}
vec3 ball(vec2 p, float k) {
    float d = min(dot(p, p), 1.0), z = sqrt(1.0 - d);
    float v = p.y * 0.50 + 0.20 * sin(p.x * 1.9 + k * 1.1) + 0.13 * sin(p.x * 1.2 - p.y * 2.3 + k * 1.7) - 0.10 * z;
    vec3 c = mix(hue(v * 0.62 + k * 0.16), hue(v * 0.3 + k * 0.16 + 0.30), 0.32);
    c = mix(c, mix(vec3(0.55, 0.78, 1.0), vec3(1.0), 0.5 + 0.5 * p.y), pow(1.0 - z, 2.2) * 0.75);
    return c * (0.90 + 0.22 * z) + 0.20 * pow(max(0.0, 1.0 - length(p - vec2(-0.28, -0.48)) * 1.5), 2.0);
}
void main() {
    const vec2 HALF = vec2(480.0, 270.0);
    vec2 at = qt_TexCoord0 * HALF * 2.0;
    float px = 1.0 / unit;
    float ring = (length(at - orb) - ripple) / (40.0 + ripple * 0.10);
    vec3 col = mix(NIGHT, hue(0.30 + ring * 0.08), exp(-ring * ring) * rippleShown);

    vec2 u = (at - orb) / squash / radius;
    float away = max(length(u) - 1.0, 0.0) * radius;
    vec3 halo = mix(mix(vec3(0.12, 0.36, 1.0), vec3(1.0, 0.55, 0.36), 0.5 + 0.5 * sin(drift * 0.8)), vec3(0.45, 0.65, 1.0), 0.35);
    col = mix(col, halo, clamp((exp(-away / (radius * 0.55 + 10.0)) * 0.62 + exp(-away / (radius * 1.2 + 16.0)) * 0.30) * lit, 0.0, 0.85));
    float light = smoothstep(0.0, 0.42, dot(u, normalize(vec2(-0.75, 0.35))) + mix(-1.45, 1.75, lit));
    col = mix(col, mix(NIGHT, ball(u, drift), light), smoothstep(1.0, 1.0 - 1.6 * px / radius, length(u)));
    // Without a little noise the dark glow shows bands.
    col += (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - 0.5) / 170.0;

    vec2 q = abs(at - HALF) - HALF + 44.0;
    float edge = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - 44.0;
    float a = smoothstep(0.0, -1.4 * px, edge);
    col += 0.10 * smoothstep(-3.0 * px, -px, edge);
    fragColor = vec4(col * a, a) * qt_Opacity;
}
