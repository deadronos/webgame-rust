in vec3 vLocalPos;
in vec2 vUv;

uniform vec3 uLocalSunDir;
uniform vec3 uSunColor;
uniform vec3 uRingColor;
uniform float uInner;
uniform float uOuter;

out vec4 fragColor;

void main() {
    float r = length(vLocalPos.xz);
    float u = (r - uInner) / max(uOuter - uInner, 0.001);
    if (u < 0.0 || u > 1.0) discard;

    // Multi-frequency Saturn-like bands + Cassini & Encke divisions
    float b1 = 0.5 + 0.5 * sin(u * 48.0);
    float b2 = 0.5 + 0.5 * sin(u * 135.0 + 1.4);
    float b3 = 0.5 + 0.5 * sin(u * 19.0 - 0.8);
    float density = (0.32 + 0.36 * b1 + 0.20 * b2 + 0.22 * b3);

    float cassini = smoothstep(0.015, 0.045, abs(u - 0.62));
    float encke = smoothstep(0.008, 0.022, abs(u - 0.84));
    float edges = smoothstep(0.0, 0.06, u) * smoothstep(1.0, 0.93, u);

    float alpha = clamp(density * cassini * encke * edges * 0.86, 0.0, 0.92);
    if (alpha < 0.01) discard;

    // Exact ray-sphere shadow test against unit planet sphere
    float b = dot(vLocalPos, uLocalSunDir);
    float shadow = 1.0;
    if (b < 0.0) {
        vec3 perp = vLocalPos - uLocalSunDir * b;
        float distSq = dot(perp, perp);
        shadow = smoothstep(0.96, 1.04, sqrt(distSq));
    }

    vec3 tint = mix(uRingColor * 0.78, uRingColor * 1.18, b1 * 0.6 + b2 * 0.4);
    vec3 col = tint * uSunColor * (0.04 + 1.12 * shadow);
    fragColor = vec4(col, alpha);
}
