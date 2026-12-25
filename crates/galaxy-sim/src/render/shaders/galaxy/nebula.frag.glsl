in vec3 vColor;
in float vOpacity;
in float vSeed;

out vec4 fragColor;

void main() {
    vec2 uv = gl_PointCoord * 2.0 - 1.0;
    float r = length(uv);
    if (r > 1.0) discard;

    float ang = vSeed * 1.7;
    mat2 rot = mat2(cos(ang), -sin(ang), sin(ang), cos(ang));
    vec2 p = rot * uv * 2.4 + vec2(vSeed, vSeed * 0.7);
    float n = noise2(p) * 0.65 + noise2(p * 2.3 + 4.1) * 0.35;

    float falloff = pow(1.0 - r, 2.15) * (0.45 + 0.85 * n);
    vec3 col = vColor * falloff * vOpacity * 1.65;
    fragColor = vec4(col, falloff * vOpacity);
}
