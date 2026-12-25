// Shared procedural noise helpers.
//
// Material shaders include this chunk once after `common/header.glsl` and keep
// only thin per-material FBM wrappers (octave count, lacunarity, step offset,
// and seed bias differ per material to preserve authored visuals).
// Seeded variants fold the per-material seed bias directly into hash31.

float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

float noise2(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = hash21(i);
    float b = hash21(i + vec2(1.0, 0.0));
    float c = hash21(i + vec2(0.0, 1.0));
    float d = hash21(i + vec2(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

float hash31Seed(vec3 p, float seed) {
    p = fract(p * 0.1031 + seed);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float hash31(vec3 p) {
    return hash31Seed(p, 0.0);
}

float noise3Seed(vec3 x, float seed) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    float n000 = hash31Seed(i + vec3(0,0,0), seed);
    float n100 = hash31Seed(i + vec3(1,0,0), seed);
    float n010 = hash31Seed(i + vec3(0,1,0), seed);
    float n110 = hash31Seed(i + vec3(1,1,0), seed);
    float n001 = hash31Seed(i + vec3(0,0,1), seed);
    float n101 = hash31Seed(i + vec3(1,0,1), seed);
    float n011 = hash31Seed(i + vec3(0,1,1), seed);
    float n111 = hash31Seed(i + vec3(1,1,1), seed);
    return mix(
        mix(mix(n000, n100, f.x), mix(n010, n110, f.x), f.y),
        mix(mix(n001, n101, f.x), mix(n011, n111, f.x), f.y),
        f.z
    );
}

float noise3(vec3 x) {
    return noise3Seed(x, 0.0);
}

// Fixed compile-time loop bounds are required for Windows Chrome: ANGLE translates
// WebGL2 GLSL to HLSL and compiles it with D3D11 fxc, which can stall/fail linking
// heavy fragment shaders that use uniform-dependent loop bounds. Quality tiers still
// select their octave count via the uniform branch inside these fixed loops.
float fbmCore4(vec3 p, int octaves, float lacunarity, vec3 offset, float seed) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++) {
        if (i < octaves) {
            v += a * noise3Seed(p, seed);
        }
        p = p * lacunarity + offset;
        a *= 0.5;
    }
    return v;
}

float fbmCore(vec3 p, int octaves, float lacunarity, vec3 offset, float seed) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++) {
        if (i < octaves) {
            v += a * noise3Seed(p, seed);
        }
        p = p * lacunarity + offset;
        a *= 0.5;
    }
    return v;
}
