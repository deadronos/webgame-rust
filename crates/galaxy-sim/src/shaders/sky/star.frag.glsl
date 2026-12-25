in vec3 vColor;
in float vBrightness;

out vec4 fragColor;

void main() {
    vec2 uv = gl_PointCoord * 2.0 - 1.0;
    float r2 = dot(uv, uv);
    if (r2 > 1.0) discard;
    float a = exp(-r2 * 5.2) * vBrightness;
    fragColor = vec4(vColor * a * 1.4, clamp(a, 0.0, 1.0));
}
