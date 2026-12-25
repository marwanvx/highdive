#version 440
layout(location = 0) in vec2 corner;
layout(location = 1) in vec2 cell;
layout(location = 2) in vec4 look;
layout(location = 0) out vec4 fragColor;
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
void main() {
    // The mesh joins the dots with stretched strips; only a real dot has a whole number.
    vec2 off = abs(cell - floor(cell + 0.5));
    if (off.x > 0.002 || off.y > 0.002) discard;
    float d = length(corner) * look.y;
    float a = (1.0 - smoothstep(look.x - 0.5 - look.w, look.x + 0.5 + look.w, d)) * clamp(look.z, 0.0, 1.4);
    vec3 c = mix(light.rgb, vec3(1.0), clamp(look.z * 0.95, 0.25, 1.0));
    fragColor = vec4(c * a, 0.0) * qt_Opacity;   // alpha 0: light adds to light
}
