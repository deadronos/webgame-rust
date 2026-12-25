in vec3 vColor;
in float vBrightness;
in float vTwinkle;

out vec4 fragColor;

void main() {
    vec2 uv = gl_PointCoord * 2.0 - 1.0;
    float r2 = dot(uv, uv);
    if (r2 > 1.0) discard;

    float core = exp(-r2 * 10.5);
    float halo = exp(-r2 * 2.6) * 0.42;
    float intensity = (core + halo) * vBrightness * vTwinkle;

    vec3 col = mix(vColor, vec3(1.0), core * 0.55) * intensity;
    fragColor = vec4(col, clamp(intensity, 0.0, 1.0));
}
