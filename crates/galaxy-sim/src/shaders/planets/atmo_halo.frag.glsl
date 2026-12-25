in vec3 vNormalWorld;
in vec3 vWorldRel;

uniform vec3 uSunDir;
uniform vec3 uAtmoColor;
uniform vec3 uSunsetColor;
uniform float uDensity;
uniform float uFade;

out vec4 fragColor;

void main() {
    vec3 N = normalize(vNormalWorld);
    vec3 V = normalize(-vWorldRel);
    // Back-face halo: dot(N, V) is negative on back hemisphere; peaks smoothly near grazing rim
    float rim = clamp(1.0 - abs(dot(N, V)), 0.0, 1.0);
    float halo = pow(rim, 4.2) * 1.65;

    float sunAlign = dot(N, uSunDir);
    float day = smoothstep(-0.32, 0.28, sunAlign);
    float twilight = exp(-pow((sunAlign + 0.04) * 4.5, 2.0));

    vec3 col = mix(uAtmoColor, uSunsetColor * 1.35, twilight * 0.72) * halo * (0.06 + 0.94 * day) * uDensity * uFade;
    float alpha = clamp(halo * (0.1 + 0.9 * day) * uDensity * uFade, 0.0, 1.0);
    fragColor = vec4(col, alpha);
}
