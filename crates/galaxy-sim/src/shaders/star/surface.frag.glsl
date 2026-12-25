in vec3 vLocalDir;
in vec3 vWorldRel;

uniform vec3 uStarColor;
uniform float uTime;

out vec4 fragColor;

// Per-material FBM parameters: 5 octaves with slowly breathing domain drift.
float fbm(vec3 p) {
    return fbmCore(
        p,
        5,
        2.15,
        vec3(0.4, -0.3, 0.2) * (0.35 + 0.35 * sin(uTime * 0.25)),
        0.0
    );
}

void main() {
    vec3 viewDir = normalize(-vWorldRel);
    float ndotv = clamp(dot(normalize(vLocalDir), viewDir), 0.0, 1.0);

    vec3 p = normalize(vLocalDir) * 4.5
        + 0.35 * vec3(sin(uTime * 0.06), -sin(uTime * 0.04), sin(uTime * 0.05));
    float granules = fbm(p + fbm(p * 1.6) * 0.8);
    float spots = smoothstep(0.28, 0.65, granules);

    // Limb darkening + hot core emission (HDR values > 1.0 feed bloom!)
    float limb = pow(ndotv, 0.45);
    vec3 hotCore = mix(uStarColor * 1.25, vec3(1.0, 0.99, 0.96), 0.55);
    vec3 cooler = uStarColor * vec3(0.85, 0.52, 0.28);
    vec3 surface = mix(cooler, hotCore, spots) * (0.75 + 1.45 * limb);

    // Bright coronal rim
    float rim = pow(1.0 - ndotv, 3.0) * 1.15;
    vec3 col = surface + uStarColor * rim * 1.3;

    fragColor = vec4(col * 1.55, 1.0);
}
