#version 440
// A picture of a video, from its light and its color, with rounded corners
// in one pass. The corners and the crop are those of the kit's rounded.frag.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 dims;
    // Top left, top right, bottom right, bottom left.
    vec4 corners;
    vec2 sourceDims;
    // 1 when the colors are coded as high definition does.
    float modern;
    // 1 when every value is used, not those between 16 and 235.
    float full;
};

layout(binding = 1) uniform sampler2D light;
layout(binding = 2) uniform sampler2D tint;

void main() {
    vec2 p = qt_TexCoord0 * dims - dims * 0.5;
    vec2 side = p.x < 0.0 ? corners.xw : corners.yz;
    float radius = p.y < 0.0 ? side.x : side.y;
    vec2 q = abs(p) - (dims * 0.5 - vec2(radius));
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    float aa = max(fwidth(d), 0.0001);
    float inside = clamp(0.5 - d / aa, 0.0, 1.0);
    vec2 span = dims / max(sourceDims, vec2(1.0));
    vec2 crop = span / max(max(span.x, span.y), 0.0001);
    vec2 uv = (qt_TexCoord0 - vec2(0.5)) * crop + vec2(0.5);

    float y = texture(light, uv).r;
    vec2 c = texture(tint, uv).rg - vec2(128.0 / 255.0);
    y = mix((y - 16.0 / 255.0) * (255.0 / 219.0), y, full);
    c = mix(c * (255.0 / 224.0), c, full);
    vec3 older = vec3(y + 1.402 * c.y, y - 0.344136 * c.x - 0.714136 * c.y, y + 1.772 * c.x);
    vec3 newer = vec3(y + 1.5748 * c.y, y - 0.187324 * c.x - 0.468124 * c.y, y + 1.8556 * c.x);
    fragColor = vec4(clamp(mix(older, newer, modern), 0.0, 1.0), 1.0) * inside * qt_Opacity;
}
