in vec3 vLocalDir;
in vec3 vNormalWorld;
in vec3 vWorldRel;

uniform vec3 uSunDir;
uniform vec3 uSunColor;
uniform vec3 uCloudColor;
uniform vec3 uSunsetColor;
uniform float uCoverage;
uniform float uOpacityScale;
uniform float uTime;
uniform float uSeed;

out vec4 fragColor;

// Per-material FBM parameters: 5 octaves seeded by the planet seed.
float fbm(vec3 p) {
    return fbmCore(p, 5, 2.1, vec3(1.7, -2.3, 3.1), uSeed * 0.00019);
}

void main() {
    // Rotate clouds slightly faster than surface + domain-warp for cyclone bands.
    // `0.008 * (TAU / 0.0005)` is an integer multiple of TAU, so the world-time wrap is seamless.
    float ang = uTime * 0.008;
    vec3 d = normalize(vLocalDir);
    vec3 rd = vec3(
        d.x * cos(ang) - d.z * sin(ang),
        d.y,
        d.x * sin(ang) + d.z * cos(ang)
    );
    vec3 warp = vec3(
        fbm(rd * 3.2),
        fbm(rd * 3.2 + 5.1),
        fbm(rd * 3.2 - 4.3)
    );
    float n = fbm(rd * 4.8 + warp * 1.15);
    float alpha = smoothstep(1.0 - uCoverage - 0.16, 1.0 - uCoverage + 0.24, n);
    alpha *= uOpacityScale * 0.84;
    if (alpha < 0.015) discard;

    vec3 N = normalize(vNormalWorld);
    float ndotl = dot(N, uSunDir);
    float lit = smoothstep(-0.12, 0.35, ndotl);
    float twilight = exp(-pow((ndotl - 0.02) * 6.5, 2.0));

    vec3 col = uCloudColor * mix(uSunColor, uSunsetColor * 1.4, twilight * 0.78) * (0.04 + 1.18 * lit);
    fragColor = vec4(col, alpha);
}
