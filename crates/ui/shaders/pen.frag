#version 440
// The point of light that writes.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf { mat4 qt_Matrix; float qt_Opacity; float light; vec4 tone; };
void main() {
    float d = length(qt_TexCoord0 - 0.5) * 44.0;
    float core = 1.0 - smoothstep(3.6, 4.8, d), glow = exp(-d / 4.6) * (1.0 - smoothstep(15.0, 21.0, d));
    vec3 c = mix(mix(vec3(1.0), tone.rgb, smoothstep(1.5, 4.8, d)), tone.rgb, light) * core + tone.rgb * glow * 0.75 * (1.0 - core);
    fragColor = vec4(c, clamp(max(core, glow * 0.75), 0.0, 1.0)) * qt_Opacity;
}
