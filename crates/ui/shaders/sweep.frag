#version 440
// A soft dim band that crosses a line of words.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf { mat4 qt_Matrix; float qt_Opacity; float band; float wide; };
layout(binding = 1) uniform sampler2D source;
void main() {
    float d = abs(qt_TexCoord0.x * wide - band) / 60.0;
    fragColor = texture(source, qt_TexCoord0) * mix(0.42, 1.0, smoothstep(0.0, 1.0, d)) * qt_Opacity;
}
