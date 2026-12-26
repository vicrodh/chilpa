#version 440
// One cover inside a made one: cut to its shape and finished, in one pass,
// so a cover of nine takes no layer and no mask.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    // The radius of its corners: half the side makes a disc.
    float corner;
    // How much of its width its sides lean, for a strip.
    float slant;
    // Which part of a wider cover shows, 0 its left and 1 its right.
    float aim;
    vec2 dims;
    vec2 sourceDims;
    // 0 as it is, 1 mono, 2 duotone, 3 faded.
    float finish;
    // The two ends of a duotone.
    vec4 dark;
    vec4 light;
};

layout(binding = 1) uniform sampler2D source;

vec3 contrasted(vec3 color, float amount) {
    return clamp((color - vec3(0.5)) * amount + vec3(0.5), 0.0, 1.0);
}

void main() {
    vec2 p = qt_TexCoord0 * dims - dims * 0.5;
    vec2 q = abs(p) - (dims * 0.5 - vec2(corner));
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - corner;
    if (slant > 0.0) {
        float across = max(slant * (1.0 - qt_TexCoord0.y) - qt_TexCoord0.x, qt_TexCoord0.x - 1.0 + slant * qt_TexCoord0.y);
        d = across * dims.x * dims.y / length(vec2(dims.y, slant * dims.x));
    }
    float aa = max(fwidth(d), 0.0001);
    float inside = clamp(0.5 - d / aa, 0.0, 1.0);

    // Fill the tile, keeping the picture's proportions.
    vec2 span = dims / max(sourceDims, vec2(1.0));
    vec2 crop = span / max(max(span.x, span.y), 0.0001);
    vec2 room = (vec2(1.0) - crop) * vec2(aim, 0.5);
    vec3 color = texture(source, qt_TexCoord0 * crop + room).rgb;

    float gray = dot(color, vec3(0.2126, 0.7152, 0.0722));
    vec3 mono = contrasted(vec3(gray), 1.12);
    vec3 duotone = max(dark.rgb, contrasted(vec3(gray), 1.25) * light.rgb);
    vec3 faded = clamp(contrasted(mix(vec3(gray), color, 0.55), 0.84) * 1.12, 0.0, 1.0);
    vec3 sepia = vec3(dot(faded, vec3(0.393, 0.769, 0.189)), dot(faded, vec3(0.349, 0.686, 0.168)), dot(faded, vec3(0.272, 0.534, 0.131)));
    faded = mix(faded, min(sepia, vec3(1.0)), 0.14);
    if (finish > 2.5) color = faded;
    else if (finish > 1.5) color = duotone;
    else if (finish > 0.5) color = mono;

    fragColor = vec4(color, 1.0) * inside * qt_Opacity;
}
