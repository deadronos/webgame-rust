in vec2 vUv;
uniform sampler2D uScene;
uniform float uThreshold;

out vec4 fragColor;

void main() {
    vec3 col = texture(uScene, vUv).rgb;
    float lum = luminance(col);
    float soft = smoothstep(uThreshold * 0.75, uThreshold * 1.6, lum);
    fragColor = vec4(col * soft, 1.0);
}
