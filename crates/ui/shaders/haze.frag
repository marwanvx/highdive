#version 440
// What lets bare words stand on any app: a soft dark breath with no edge.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float held;    // under the user's hand it firms up into something to hold
    float feather;
    vec2 area;
    vec4 tone;
    vec4 base;     // dark on a dark screen, light on a light one
};
float noise(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
    vec2 p = qt_TexCoord0 * area - area * 0.5, h = area * 0.5 - feather;
    vec2 q = abs(p) - h + 22.0;
    float d = min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - 22.0;
    // Full under every letter, then it falls off like breath and is gone before the border.
    float s = 1.0 - smoothstep(-feather * 0.3, feather * 0.95, d);
    float hold = d - 7.0;
    float firm = 1.0 - smoothstep(-0.7, 0.7, hold);
    float a = mix(0.90 * s, max(0.88 * firm, 0.25 * s), held);
    a += (noise(p) - 0.5) / 120.0 * step(0.01, a);
    float rim = held * exp(-pow((hold + 0.7) / 0.8, 2.0)) * 0.28;
    fragColor = vec4(base.rgb * a + mix(tone.rgb, vec3(1.0), 0.6) * rim, clamp(a + rim, 0.0, 1.0)) * qt_Opacity;
}
