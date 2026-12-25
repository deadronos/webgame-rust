in vec2 vUv;

uniform vec3 uStarColor;
uniform float uTime;
uniform float uIntensity;

out vec4 fragColor;

void main() {
    float r = length(vUv);
    if (r > 1.0) discard;

    float ang = atan(vUv.y, vUv.x);
    float rays = 0.72
        + 0.16 * sin(ang * 7.0 + uTime * 0.35)
        + 0.12 * sin(ang * 13.0 - uTime * 0.52);

    // Subtle 4-point optical diffraction spikes
    float spikeH = exp(-abs(vUv.y) * 26.0) * exp(-abs(vUv.x) * 2.6);
    float spikeV = exp(-abs(vUv.x) * 26.0) * exp(-abs(vUv.y) * 2.6);

    float core = exp(-r * 6.5) * 1.8;
    float halo = pow(1.0 - r, 2.8) * rays * 0.85;
    float total = (core + halo + (spikeH + spikeV) * 0.38) * uIntensity;

    vec3 col = mix(uStarColor, vec3(1.0), clamp(core * 0.5, 0.0, 1.0)) * total;
    fragColor = vec4(col, clamp(total, 0.0, 1.0));
}
