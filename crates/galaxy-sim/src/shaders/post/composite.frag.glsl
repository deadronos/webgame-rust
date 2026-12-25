in vec2 vUv;
uniform sampler2D uScene;
uniform sampler2D uBloom;
uniform float uExposure;
uniform float uBloomStrength;

out vec4 fragColor;

void main() {
    vec3 scene = texture(uScene, vUv).rgb;
    vec3 bloom = texture(uBloom, vUv).rgb;

    vec3 hdr = (scene + bloom * uBloomStrength) * uExposure;
    vec3 mapped = acesFilm(hdr);

    // Subtle cinematic edge vignette
    vec2 centered = vUv * 2.0 - 1.0;
    float vig = 1.0 - dot(centered, centered) * 0.14;
    mapped *= clamp(vig, 0.72, 1.0);

    // Linear to sRGB
    vec3 srgb = pow(max(mapped, vec3(0.0)), vec3(1.0 / 2.2));
    fragColor = vec4(srgb, 1.0);
}
