#version 440
// One body of dots, moved on the graphics card. Every state is a shape the same dots take.
layout(location = 0) in vec4 qt_Vertex;
layout(location = 1) in vec2 qt_MultiTexCoord0;
layout(location = 0) out vec2 corner;
layout(location = 1) out vec2 cell;
layout(location = 2) out vec4 look;   // radius, extent, brightness, softness
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float shapeA;
    float shapeB;
    float age;
    float clock;
    float low;
    float mid;
    float high;
    vec2 cells;
    vec2 area;
    vec4 light;
};
const float TAU = 6.2831853;
float hash(float a, float b) { return fract(sin(a * 12.9898 + b * 78.233) * 43758.5453); }
vec3 turn(vec3 p, float yaw, float tilt) {
    float cy = cos(yaw), sy = sin(yaw), ct = cos(tilt), st = sin(tilt);
    p = vec3(p.x * cy + p.z * sy, p.y, -p.x * sy + p.z * cy);
    return vec3(p.x, p.y * ct - p.z * st, p.y * st + p.z * ct);
}
vec3 fib(float i, float n) {
    float y = 1.0 - 2.0 * (i + 0.5) / n, a = i * 2.399963;
    float r = sqrt(max(0.0, 1.0 - y * y));
    return vec3(r * cos(a), y, r * sin(a));
}
// position, then size and brightness
vec3 place(float shape, float i, float n, float t, out vec2 sb) {
    vec3 f = fib(i, n), p;
    float u = i / (n - 1.0), h = hash(i, 1.7), g = hash(i, 5.3);
    sb = vec2(1.0);
    if (shape < 0.5) {                      // idle: calm, whole
        p = turn(f * (0.80 + 0.02 * sin(t * 1.3)), t * 0.2, 0.35);
        sb = vec2(0.9, 0.8);
    } else if (shape < 1.5) {               // listening: low sounds swell it, high ones ripple it
        float r = 0.66 + 0.24 * low + 0.17 * mid * sin(f.y * 6.0 - t * 8.0) + 0.13 * high * sin(f.x * 19.0 + f.z * 15.0 + t * 17.0);
        p = turn(f * r, t * 0.45, 0.3);
        sb = vec2(0.95 + 0.35 * low, 0.75 + 0.5 * mid);
    } else if (shape < 2.5) {               // thinking: twists on itself, a thought passes through
        p = turn(turn(f, f.y * 2.8 * sin(t * 0.8), 0.0), t * 0.8, 0.42) * 0.93;
        float band = exp(-pow((p.y - sin(t * 2.2) * 1.05) * 3.8, 2.0));
        sb = vec2(0.72 + 0.7 * band, 0.3 + 1.2 * band);
    } else if (shape < 3.5) {               // working: orbits with bright heads
        float o = mod(i, 6.0), k = fract(floor(i / 6.0) / floor(n / 6.0));
        float s = hash(o, 3.1) > 0.5 ? 1.0 : -1.0;
        float a = t * s * (1.7 + hash(o, 8.9) * 1.2) + s * k * TAU * 0.7;
        float r = 0.5 + 0.44 * o / 5.0 + (g - 0.5) * 0.05 * (1.0 - k);
        p = turn(vec3(cos(a) * r, 0.0, sin(a) * r), o * 1.05, 0.5 + o * 0.53);
        sb = vec2(0.45 + 1.0 * k * k, 0.12 + 1.2 * k * k * k);
    } else if (shape < 4.5) {               // asking: an open ring, turned to you
        float a = u * TAU * 5.0, r = 0.80 + 0.13 * (g - 0.5) + 0.05 * sin(t * 2.4);
        p = vec3(cos(a) * r, sin(a) * r, 0.3 * (h - 0.5));
        sb = vec2(0.95, 0.4 + 0.9 * pow(max(0.0, cos(a - t * 1.7)), 2.0));
    } else if (shape < 6.5) {               // done: a check; wrong: an exclamation mark
        vec2 q, away = (vec2(h, g) - 0.5) * 0.17;
        if (shape < 5.5) q = u < 0.36 ? mix(vec2(-0.62, 0.0), vec2(-0.17, -0.46), u / 0.36) : mix(vec2(-0.17, -0.46), vec2(0.68, 0.50), (u - 0.36) / 0.64);
        else q = u < 0.8 ? vec2(0.0, mix(0.78, -0.22, u / 0.8)) : vec2(0.0, -0.60);
        p = vec3(q + away, 0.3 * (h - 0.5));
        sb = vec2(0.95, 0.85);
    } else if (shape < 7.5) {               // typing: lines of text running past
        float lane = mod(i, 5.0), x = fract(h - 0.0 + t * (0.42 + 0.1 * hash(lane, 2.0)));
        float word = step(0.32, hash(floor(h * 9.0), lane));
        p = vec3((x * 2.0 - 1.0) * 0.95, (lane - 2.0) * 0.30 + (g - 0.5) * 0.085, 0.25);
        float inside = smoothstep(1.0, 0.75, length(p.xy * vec2(1.0, 1.05)));
        sb = vec2(0.9, inside * word * (0.35 + 0.9 * x));
    } else if (shape < 8.5) {               // reading: a page and the line of light going down it
        float c = mod(i, 26.0), r = floor(i / 26.0), rows = ceil(n / 26.0);
        p = vec3((c / 25.0 * 2.0 - 1.0) * 0.62, 0.84 - r / (rows - 1.0) * 1.68, 0.1);
        p = turn(p, 0.35 * sin(t * 0.9), 0.0);
        float d = p.y - (0.95 - fract(t * 0.62) * 1.9);
        float ink = step(0.25, hash(floor(c / 5.0), floor(r / 2.0)));
        sb = vec2(0.8 + 0.5 * exp(-d * d * 60.0), (0.15 + 0.3 * step(0.0, d)) * ink + 1.3 * exp(-d * d * 60.0));
    } else if (shape < 9.5) {               // clicking: a point, and the ring it sends out
        float ring = mod(i, 4.0), a = u * TAU * 23.0;
        float w = fract(t * 1.05 + ring / 3.0);
        float r = ring > 2.5 ? 0.15 * sqrt(g) : 0.14 + 0.80 * (1.0 - pow(1.0 - w, 2.2));
        p = vec3(cos(a) * r, sin(a) * r, ring > 2.5 ? 0.6 : 0.0);
        sb = vec2(ring > 2.5 ? 1.15 : 0.95, ring > 2.5 ? 1.0 : 0.95 * (1.0 - w));
    } else if (shape < 10.5) {              // scrolling: a drum of lines rolling by
        float row = mod(i, 15.0), a = row / 15.0 * TAU + t * 2.1;
        p = vec3((fract(h * 1.0) * 2.0 - 1.0) * 0.72, sin(a) * 0.86, cos(a) * 0.86);
        sb = vec2(0.95, 0.75 * smoothstep(-0.2, 0.8, p.z) + 0.1);
    } else {                                // opening: a window drawing itself
        float side = u * 5.0, w = 0.80, k = fract(side), e = floor(side);
        vec2 q = e < 0.5 ? vec2(mix(-w, w, k), 0.62) : e < 1.5 ? vec2(w, mix(0.62, -0.62, k)) : e < 2.5 ? vec2(mix(w, -w, k), -0.62) : e < 3.5 ? vec2(-w, mix(-0.62, 0.62, k)) : vec2(mix(-w, w, k), 0.32);
        p = turn(vec3(q + (vec2(h, g) - 0.5) * 0.07, 0.0), 0.55 * sin(t * 1.5), 0.12) * (0.90 + 0.05 * sin(t * 3.0));
        sb = vec2(0.95, 0.45 + 0.9 * pow(max(0.0, cos(u * TAU - t * 3.2)), 4.0));
    }
    return p;
}
void main() {
    vec2 at = floor(qt_MultiTexCoord0 * (2.0 * cells - 1.0) + 0.5);
    corner = mod(at, 2.0) * 2.0 - 1.0;
    cell = floor(at / 2.0);
    float n = cells.x * cells.y, i = cell.y * cells.x + cell.x;
    vec2 a, b;
    vec3 to = place(shapeB, i, n, clock, b), p = to;
    float k = clamp((age - hash(i, 1.3) * 0.2) / 0.5, 0.0, 1.0);
    if (k < 1.0) {
        vec3 from = place(shapeA, i, n, clock, a);
        float e = k * k * k * (k * (k * 6.0 - 15.0) + 10.0), arc = sin(3.14159 * k);
        p = turn(mix(from, to, e), arc * 0.9, 0.0) * (1.0 + arc * 0.30 * (hash(i, 9.1) - 0.25));
        b = mix(a, b, e);
    }
    float near = 1.0 / (1.0 - p.z * 0.22), half_ = min(area.x, area.y) * 0.5, unit = half_ / 24.0;
    float depth = clamp(p.z * 0.5 + 0.5, 0.0, 1.0);
    float soft = abs(p.z - 0.35) * 0.55 * unit;          // out of focus, front and back
    float r = (0.17 + 0.33 * depth) * b.x * unit * near;
    float ext = r + soft + 0.8;
    vec2 pos = area * 0.5 + vec2(p.x, -p.y) * half_ * 0.88 * near + corner * ext;
    look = vec4(r, ext, b.y * (0.12 + 0.95 * depth) * (r * r + 0.12) / ((r + soft * 0.8) * (r + soft * 0.8) + 0.12), soft);
    gl_Position = qt_Matrix * vec4(pos, 0.0, 1.0);
}
