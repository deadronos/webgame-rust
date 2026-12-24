/// GLSL ES 3.00 shaders for every scale of the simulation:
/// - Spiral galaxy stars & volumetric nebula sprites
/// - Deep sky dome starfield & atmospheric sky scattering
/// - Dynamic turbulent star photosphere & coronal bloom
/// - Distant planets, gas giants, clouds, planetary rings (with eclipse shadow)
/// - Adaptive f64-precision quadtree planetary terrain (all 7 archetypes + oceans + cities + lava + aerial haze)
/// - HDR Bloom bright-pass, separable Gaussian blur, and ACES Filmic composite
///
/// Clock contract:
/// - `uTime` in world shaders (star plasma/corona, terrain ocean/lava/biolum, clouds, gas giants)
///   is the wrapped simulation clock. It freezes while paused and scales with world time scale.
/// - `uTime` in decorative twinkle shaders (galaxy stars, sky stars) is the wrapped ornament clock.
///   It always advances with wall time.
/// - Both clocks wrap at periods that preserve the phase of every authored rate in these shaders
///   (world: 2π/0.0005 s; ornament: 2π/0.1 s), and all time-varying noise offsets are periodic
///   functions of `uTime` so wrapping never creates a visual discontinuity.
pub const GALAXY_STAR_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aColor;
layout(location = 2) in float aSize;
layout(location = 3) in float aBrightness;

uniform mat4 uViewProj;
uniform vec3 uCamPos;
uniform float uPointScale;
uniform float uAlpha;
uniform float uTime;

out vec3 vColor;
out float vBrightness;
out float vTwinkle;

void main() {
    vec3 rel = aPos - uCamPos;
    vec4 clip = uViewProj * vec4(rel, 1.0);
    gl_Position = clip;

    float dist = max(length(rel), 1.0);
    float ps = (aSize * uPointScale) / pow(dist * 0.000045 + 0.35, 0.72);
    gl_PointSize = clamp(ps, 1.0, 26.0);

    float twinkle = 0.88 + 0.12 * sin(uTime * 2.4 + dot(aPos, vec3(0.013, 0.027, 0.019)));
    vColor = aColor;
    vBrightness = aBrightness * uAlpha;
    vTwinkle = twinkle;
}
"#;

pub const GALAXY_STAR_FS: &str = r#"#version 300 es
precision highp float;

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
"#;

pub const GALAXY_NEBULA_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aColor;
layout(location = 2) in float aRadius;
layout(location = 3) in float aOpacity;
layout(location = 4) in float aSeed;

uniform mat4 uViewProj;
uniform vec3 uCamPos;
uniform float uViewportHeight;
uniform float uAlpha;

out vec3 vColor;
out float vOpacity;
out float vSeed;

void main() {
    vec3 rel = aPos - uCamPos;
    vec4 clip = uViewProj * vec4(rel, 1.0);
    gl_Position = clip;

    float dist = max(clip.w, 1200.0);
    float ps = (aRadius * uViewportHeight * 1.15) / dist;
    gl_PointSize = clamp(ps, 4.0, 420.0);

    // Gently fade nebulae if camera flies right through their center
    float nearFade = smoothstep(800.0, 6500.0, length(rel));
    vColor = aColor;
    vOpacity = aOpacity * uAlpha * nearFade;
    vSeed = aSeed;
}
"#;

pub const GALAXY_NEBULA_FS: &str = r#"#version 300 es
precision highp float;

in vec3 vColor;
in float vOpacity;
in float vSeed;

out vec4 fragColor;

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
"#;

pub const SKY_DOME_VS: &str = r#"#version 300 es
precision highp float;

const vec2 POS[3] = vec2[3](
    vec2(-1.0, -1.0),
    vec2(3.0, -1.0),
    vec2(-1.0, 3.0)
);

out vec2 vUv;

void main() {
    vec2 p = POS[gl_VertexID];
    vUv = p * 0.5 + 0.5;
    gl_Position = vec4(p, 0.9999, 1.0);
}
"#;

/// Full-screen background sky shader: blends deep space Milky Way glow + planetary Rayleigh/Mie sky dome
/// smoothly as the camera enters a planet's atmosphere!
pub const SKY_DOME_FS: &str = r#"#version 300 es
precision highp float;

in vec2 vUv;

uniform mat4 uInvViewProj;
uniform vec3 uSunDir;
uniform vec3 uPlanetUp;
uniform vec3 uAtmoColor;
uniform vec3 uSunsetColor;
uniform float uAtmoBlend;     // 0 in space, 1 at planet surface
uniform float uAtmoDensity;
uniform float uGalaxyBgFade;  // subtle Milky Way band visibility in system view

out vec4 fragColor;

float hash31(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float noise3(vec3 x) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    float n000 = hash31(i + vec3(0,0,0));
    float n100 = hash31(i + vec3(1,0,0));
    float n010 = hash31(i + vec3(0,1,0));
    float n110 = hash31(i + vec3(1,1,0));
    float n001 = hash31(i + vec3(0,0,1));
    float n101 = hash31(i + vec3(1,0,1));
    float n011 = hash31(i + vec3(0,1,1));
    float n111 = hash31(i + vec3(1,1,1));
    float x00 = mix(n000, n100, f.x);
    float x10 = mix(n010, n110, f.x);
    float x01 = mix(n001, n101, f.x);
    float x11 = mix(n011, n111, f.x);
    return mix(mix(x00, x10, f.y), mix(x01, x11, f.y), f.z);
}

float fbm3(vec3 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++) {
        v += a * noise3(p);
        p = p * 2.07 + vec3(13.1, 7.7, -5.3);
        a *= 0.5;
    }
    return v;
}

void main() {
    vec2 ndc = vUv * 2.0 - 1.0;
    vec4 farWorld = uInvViewProj * vec4(ndc, 1.0, 1.0);
    vec3 viewDir = normalize(farWorld.xyz / farWorld.w);

    // Subtle deep-space cosmic backdrop & Milky Way band
    vec3 tilted = vec3(
        viewDir.x,
        viewDir.y * 0.848 - viewDir.z * 0.530,
        viewDir.y * 0.530 + viewDir.z * 0.848
    );
    float band = exp(-pow(tilted.y * 3.8, 2.0));
    float cloud = fbm3(tilted * 4.5);
    float dust = smoothstep(0.35, 0.72, fbm3(tilted * 7.5 + 3.2));

    vec3 spaceCol = vec3(0.004, 0.006, 0.013);
    vec3 milky = mix(vec3(0.04, 0.06, 0.14), vec3(0.16, 0.12, 0.22), cloud);
    spaceCol += milky * band * (1.0 - dust * 0.65) * 0.48 * uGalaxyBgFade;

    // Planetary atmospheric sky scattering when inside/near atmosphere
    if (uAtmoBlend > 0.001) {
        float sunElev = dot(uPlanetUp, uSunDir);
        float dayFactor = smoothstep(-0.24, 0.30, sunElev);
        float twilight = exp(-pow((sunElev + 0.03) * 4.2, 2.0));

        float viewElev = dot(viewDir, uPlanetUp);
        float horizon = pow(1.0 - clamp(abs(viewElev), 0.0, 1.0), 3.4);
        float sunDot = max(dot(viewDir, uSunDir), 0.0);

        // Rayleigh zenith-to-horizon gradient (deep rich sapphire/cobalt zenith -> golden-amber horizon band)
        vec3 zenithCol = uAtmoColor * mix(0.014, 0.16, dayFactor);
        vec3 horizonCol = mix(uAtmoColor * 0.72, uSunsetColor * 1.12, twilight * 0.80 + pow(sunDot, 3.0) * 0.45);
        vec3 sky = mix(zenithCol, horizonCol * (0.12 + 0.58 * dayFactor + 0.45 * twilight), pow(horizon, 1.35));

        // Mie forward-scattered solar halo
        float mie = pow(sunDot, 16.0) * 0.42 + pow(sunDot, 180.0) * 2.0;
        vec3 sunGlow = mix(uSunsetColor, vec3(1.0, 0.96, 0.88), clamp(dayFactor * 1.2, 0.0, 1.0));
        sky += sunGlow * mie * (0.20 + 0.72 * dayFactor + 0.55 * twilight);

        // Subtle night airglow so dark terrain isn't flat black
        sky += uAtmoColor * 0.018 * (1.0 - dayFactor);

        // Fade sky below horizon smoothly so ground looks grounded
        float upperSky = smoothstep(-0.35, 0.05, viewElev);
        sky *= mix(0.45, 1.0, upperSky) * uAtmoDensity;

        float skyOpaque = clamp(uAtmoBlend * (0.18 + 0.82 * dayFactor + 0.55 * twilight), 0.0, 1.0);
        spaceCol = mix(spaceCol, sky, skyOpaque) + sky * uAtmoBlend * 0.25;
    }

    fragColor = vec4(spaceCol, 1.0);
}
"#;

pub const SKY_STAR_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aDir;
layout(location = 1) in vec3 aColor;
layout(location = 2) in float aSize;
layout(location = 3) in float aBrightness;

uniform mat4 uViewProjNoTrans;
uniform float uAlpha;
uniform float uTime;

out vec3 vColor;
out float vBrightness;

void main() {
    vec4 clip = uViewProjNoTrans * vec4(aDir, 1.0);
    gl_Position = vec4(clip.xy, clip.w * 0.9998, clip.w);
    gl_PointSize = clamp(aSize * 1.65, 1.1, 4.5);

    float twinkle = 0.82 + 0.18 * sin(uTime * 3.1 + dot(aDir, vec3(71.3, 113.7, 53.9)));
    vColor = aColor;
    vBrightness = aBrightness * uAlpha * twinkle;
}
"#;

pub const SKY_STAR_FS: &str = r#"#version 300 es
precision highp float;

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
"#;

/// Turbulent animated plasma star photosphere.
pub const STAR_SURFACE_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aNormal;

uniform mat4 uViewProj;
uniform vec3 uOffset;
uniform float uRadius;

out vec3 vLocalDir;
out vec3 vWorldRel;

void main() {
    vec3 rel = uOffset + aPos * uRadius;
    vLocalDir = normalize(aNormal);
    vWorldRel = rel;
    gl_Position = uViewProj * vec4(rel, 1.0);
}
"#;

pub const STAR_SURFACE_FS: &str = r#"#version 300 es
precision highp float;

in vec3 vLocalDir;
in vec3 vWorldRel;

uniform vec3 uStarColor;
uniform float uTime;

out vec4 fragColor;

float hash31(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float noise3(vec3 x) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    float n000 = hash31(i + vec3(0,0,0));
    float n100 = hash31(i + vec3(1,0,0));
    float n010 = hash31(i + vec3(0,1,0));
    float n110 = hash31(i + vec3(1,1,0));
    float n001 = hash31(i + vec3(0,0,1));
    float n101 = hash31(i + vec3(1,0,1));
    float n011 = hash31(i + vec3(0,1,1));
    float n111 = hash31(i + vec3(1,1,1));
    return mix(
        mix(mix(n000, n100, f.x), mix(n010, n110, f.x), f.y),
        mix(mix(n001, n101, f.x), mix(n011, n111, f.x), f.y),
        f.z
    );
}

float fbm(vec3 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++) {
        v += a * noise3(p);
        p = p * 2.15 + vec3(0.4, -0.3, 0.2) * (0.35 + 0.35 * sin(uTime * 0.25));
        a *= 0.5;
    }
    return v;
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
"#;

/// Billboard solar corona + volumetric glare & diffraction rays.
pub const CORONA_VS: &str = r#"#version 300 es
precision highp float;

const vec2 QUAD[6] = vec2[6](
    vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
    vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0)
);

uniform mat4 uViewProj;
uniform vec3 uOffset;
uniform vec3 uCamRight;
uniform vec3 uCamUp;
uniform float uSize;

out vec2 vUv;

void main() {
    vec2 q = QUAD[gl_VertexID];
    vUv = q;
    vec3 world = uOffset + (uCamRight * q.x + uCamUp * q.y) * uSize;
    gl_Position = uViewProj * vec4(world, 1.0);
}
"#;

pub const CORONA_FS: &str = r#"#version 300 es
precision highp float;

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
"#;

/// Orbit path line shader for star system overview.
pub const ORBIT_LINE_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aPos;

uniform mat4 uViewProj;
uniform vec3 uCenterOffset;

void main() {
    gl_Position = uViewProj * vec4(uCenterOffset + aPos, 1.0);
}
"#;

pub const ORBIT_LINE_FS: &str = r#"#version 300 es
precision highp float;

uniform vec3 uColor;
uniform float uAlpha;

out vec4 fragColor;

void main() {
    fragColor = vec4(uColor, uAlpha);
}
"#;

/// Adaptive f64-precision Quadtree Planetary Terrain Shader!
/// Renders all solid planet archetypes with biome shading, triplanar micro-detail, animated oceans,
/// night-side city lights, glowing volcanic magma, bioluminescent alien valleys, cloud shadows,
/// planetary ring shadows, and aerial perspective haze!
pub const TERRAIN_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aPosRel;
layout(location = 1) in vec3 aNormal;
layout(location = 2) in vec3 aUnitDir;
layout(location = 3) in float aElevation;
layout(location = 4) in float aBiome;

uniform mat4 uViewProj;
uniform mat3 uPlanetRot;
uniform vec3 uPatchOffsetCam; // (planet_rot * patch.center_local - cam_rel_planet) in f32!

out vec3 vNormalWorld;
out vec3 vUnitDir;
out vec3 vWorldRelCam;
out float vElevation;
out float vBiome;

void main() {
    vec3 rotRel = uPlanetRot * aPosRel;
    vec3 worldRel = uPatchOffsetCam + rotRel;
    vNormalWorld = normalize(uPlanetRot * aNormal);
    vUnitDir = normalize(aUnitDir);
    vWorldRelCam = worldRel;
    vElevation = aElevation;
    vBiome = aBiome;
    gl_Position = uViewProj * vec4(worldRel, 1.0);
}
"#;

pub const TERRAIN_FS: &str = r#"#version 300 es
precision highp float;

in vec3 vNormalWorld;
in vec3 vUnitDir;
in vec3 vWorldRelCam;
in float vElevation;
in float vBiome;

uniform vec3 uSunDir;
uniform vec3 uSunColor;
uniform vec3 uPlanetCenterRelCam;
uniform mat3 uPlanetRot;
uniform int uArchetype;        // 0=Terran, 1=Volcanic, 2=Glacial, 3=Desert, 4=Biolum, 5=Gas, 6=Moon
uniform float uTime;
uniform float uHasOcean;
uniform vec3 uOceanDeep;
uniform vec3 uOceanShallow;
uniform vec3 uAtmoColor;
uniform vec3 uSunsetColor;
uniform float uAtmoDensity;
uniform float uAtmoBlend;      // aerial perspective intensity
uniform float uHasCityLights;
uniform float uHasLava;
uniform float uHasBiolum;
uniform float uHasRings;
uniform float uRingInner;
uniform float uRingOuter;
uniform float uSeed;

out vec4 fragColor;

float hash31(vec3 p) {
    p = fract(p * 0.1031 + uSeed * 0.00013);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float noise3(vec3 x) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    float n000 = hash31(i + vec3(0,0,0));
    float n100 = hash31(i + vec3(1,0,0));
    float n010 = hash31(i + vec3(0,1,0));
    float n110 = hash31(i + vec3(1,1,0));
    float n001 = hash31(i + vec3(0,0,1));
    float n101 = hash31(i + vec3(1,0,1));
    float n011 = hash31(i + vec3(0,1,1));
    float n111 = hash31(i + vec3(1,1,1));
    return mix(
        mix(mix(n000, n100, f.x), mix(n010, n110, f.x), f.y),
        mix(mix(n001, n101, f.x), mix(n011, n111, f.x), f.y),
        f.z
    );
}

float fbmMicro(vec3 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++) {
        v += a * noise3(p);
        p = p * 2.13 + vec3(4.2, -3.1, 2.7);
        a *= 0.5;
    }
    return v;
}

/// Shadow cast by planetary rings onto the planet's surface!
float ringShadow(vec3 localPos, vec3 localSunDir) {
    if (uHasRings < 0.5) return 1.0;
    if (abs(localSunDir.y) < 0.001) return 1.0;
    float t = -localPos.y / localSunDir.y;
    if (t <= 0.0) return 1.0;
    vec3 hit = localPos + localSunDir * t;
    float r = length(hit.xz);
    if (r < uRingInner || r > uRingOuter) return 1.0;
    float u = (r - uRingInner) / (uRingOuter - uRingInner);
    float bands = 0.45 + 0.55 * sin(u * 42.0) * sin(u * 17.0);
    float cassini = smoothstep(0.02, 0.05, abs(u - 0.62));
    float edgeFade = smoothstep(0.0, 0.07, u) * smoothstep(1.0, 0.92, u);
    float opacity = clamp(bands * cassini * edgeFade * 0.72, 0.0, 0.78);
    return 1.0 - opacity;
}

void main() {
    vec3 viewDir = normalize(-vWorldRelCam);
    vec3 sphereUpWorld = normalize(uPlanetRot * vUnitDir);
    vec3 N = normalize(vNormalWorld);

    float dist = length(vWorldRelCam);
    float slope = 1.0 - clamp(dot(N, sphereUpWorld), 0.0, 1.0);
    float lat = abs(vUnitDir.y);

    // High-frequency procedural micro-detail + micro-normal relief for crisp rocky crags!
    float micro1 = fbmMicro(vUnitDir * 140.0);
    float micro2 = fbmMicro(vUnitDir * 520.0);
    float micro = mix(micro1, micro2, smoothstep(0.28, 0.015, dist));
    if (uHasOcean < 0.5 || vElevation >= 0.0) {
        float epsM = 0.0008;
        float mx = fbmMicro((vUnitDir + vec3(epsM, 0.0, 0.0)) * 240.0) - micro1;
        float my = fbmMicro((vUnitDir + vec3(0.0, epsM, 0.0)) * 240.0) - micro1;
        float mz = fbmMicro((vUnitDir + vec3(0.0, 0.0, epsM)) * 240.0) - micro1;
        vec3 bumpWorld = uPlanetRot * vec3(mx, my, mz);
        N = normalize(N - bumpWorld * 1.45);
    }

    vec3 albedo = vec3(0.5);
    vec3 emissive = vec3(0.0);
    float roughness = 0.85;
    float specularStrength = 0.08;
    bool isOcean = (uHasOcean > 0.5 && vElevation < 0.0);

    if (isOcean) {
        // Animated ocean surface with coastal turquoise shallows & crisp specular waves
        float depth = clamp(-vElevation * 4.5, 0.0, 1.0);
        albedo = mix(uOceanShallow, uOceanDeep, pow(depth, 0.58));

        // Perturb water normal with animated multi-scale ripples (periodic world-clock motion)
        vec3 wp1 = vUnitDir * 280.0
            + 2.5 * vec3(sin(uTime * 0.35), sin(uTime * 0.18), -sin(uTime * 0.26));
        vec3 wp2 = vUnitDir * 720.0
            + 2.0 * vec3(-sin(uTime * 0.55), sin(uTime * 0.42), sin(uTime * 0.31));
        float wA = noise3(wp1) - 0.5;
        float wB = noise3(wp2) - 0.5;
        vec3 tangent = normalize(cross(sphereUpWorld, vec3(0.0, 1.0, 0.01)));
        vec3 bitangent = normalize(cross(sphereUpWorld, tangent));
        N = normalize(sphereUpWorld + (tangent * wA + bitangent * wB) * 0.055);

        // Subtle shoreline foam
        float foam = smoothstep(-0.014, 0.0, vElevation) * smoothstep(0.35, 0.72, micro1);
        albedo = mix(albedo, vec3(0.86, 0.94, 0.98), foam * 0.65);
        roughness = 0.14;
        specularStrength = 0.85;
    } else if (uArchetype == 0) {
        // TERRAN: beaches, lush forests, golden steppes, granite cliffs, snow-capped alpine peaks
        vec3 sand = vec3(0.76, 0.69, 0.50);
        vec3 lushForest = vec3(0.09, 0.26, 0.11);
        vec3 meadow = vec3(0.22, 0.38, 0.14);
        vec3 savanna = vec3(0.52, 0.45, 0.24);
        vec3 rock = vec3(0.34, 0.32, 0.30);
        vec3 darkCliff = vec3(0.20, 0.19, 0.21);
        vec3 snow = vec3(0.92, 0.95, 0.99);

        vec3 veg = mix(savanna, mix(meadow, lushForest, vBiome), smoothstep(0.18, 0.72, vBiome));
        albedo = mix(sand, veg, smoothstep(0.012, 0.065, vElevation));
        albedo = mix(albedo, rock, smoothstep(0.22, 0.48, vElevation));
        albedo = mix(albedo, darkCliff, smoothstep(0.05, 0.22, slope));

        float snowLine = 0.36 - lat * 0.28 + (micro - 0.5) * 0.06;
        float snowMask = smoothstep(snowLine, snowLine + 0.12, vElevation + lat * 0.12) * (1.0 - smoothstep(0.20, 0.46, slope));
        albedo = mix(albedo, snow, snowMask);
        albedo *= 0.82 + 0.36 * micro;
        roughness = mix(0.88, 0.38, snowMask);
    } else if (uArchetype == 1) {
        // VOLCANIC: charred obsidian basalt, sulfur ridges, glowing HDR magma fissures!
        vec3 basalt = vec3(0.08, 0.07, 0.08);
        vec3 ash = vec3(0.22, 0.17, 0.15);
        vec3 sulfur = vec3(0.46, 0.30, 0.14);
        albedo = mix(basalt, ash, smoothstep(0.1, 0.65, vElevation));
        albedo = mix(albedo, sulfur, smoothstep(0.45, 0.85, micro1) * smoothstep(0.15, 0.55, slope));
        albedo *= 0.78 + 0.42 * micro;

        if (uHasLava > 0.5) {
            float pulse = 0.84 + 0.16 * sin(uTime * 2.1 + micro1 * 14.0);
            float lavaMask = smoothstep(0.28, 0.04, vElevation) + vBiome * smoothstep(0.42, 0.10, vElevation) * 0.75;
            lavaMask = clamp(lavaMask, 0.0, 1.0);
            vec3 lavaDrift = 1.5 * vec3(sin(uTime * 0.04), cos(uTime * 0.04), sin(uTime * 0.04));
            float crust = smoothstep(0.20, 0.68, fbmMicro(vUnitDir * 130.0 + lavaDrift));
            vec3 magmaCol = mix(vec3(1.6, 0.18, 0.02), vec3(3.4, 1.75, 0.32), crust * pulse);
            emissive += magmaCol * lavaMask * 2.1;
            roughness = mix(0.85, 0.28, lavaMask);
        }
    } else if (uArchetype == 2) {
        // GLACIAL: fractured sapphire ice shelves, crystalline snow ridges, turquoise sub-surface glow
        vec3 deepIce = vec3(0.16, 0.42, 0.64);
        vec3 paleIce = vec3(0.64, 0.82, 0.94);
        vec3 snow = vec3(0.90, 0.95, 1.0);
        albedo = mix(deepIce, paleIce, smoothstep(-0.08, 0.28, vElevation));
        albedo = mix(albedo, snow, smoothstep(0.22, 0.62, vElevation) * (1.0 - slope * 0.65));
        albedo = mix(albedo, vec3(0.12, 0.34, 0.55), smoothstep(0.14, 0.42, slope));
        albedo *= 0.85 + 0.30 * micro;
        roughness = mix(0.24, 0.48, micro);
        specularStrength = 0.55;
    } else if (uArchetype == 3) {
        // DESERT: terraced red sandstone strata, ochre dunes, dusty dark canyon rock
        vec3 duneGold = vec3(0.76, 0.49, 0.28);
        vec3 redSand = vec3(0.64, 0.29, 0.16);
        vec3 strataDark = vec3(0.34, 0.16, 0.11);
        vec3 mesaTop = vec3(0.82, 0.58, 0.36);

        float bands = sin(vElevation * 38.0 + micro1 * 4.0) * 0.5 + 0.5;
        albedo = mix(redSand, duneGold, bands);
        albedo = mix(albedo, strataDark, smoothstep(0.10, 0.38, slope));
        albedo = mix(albedo, mesaTop, smoothstep(0.45, 0.85, vElevation) * (1.0 - slope));
        albedo *= 0.82 + 0.36 * micro;
        roughness = 0.90;
    } else if (uArchetype == 4) {
        // BIOLUMINESCENT: dark obsidian/indigo alien ridges + glowing cyan/violet bioluminescent canyons!
        vec3 indigoRock = vec3(0.10, 0.11, 0.20);
        vec3 tealMoss = vec3(0.08, 0.26, 0.28);
        vec3 violetPeak = vec3(0.24, 0.16, 0.36);
        albedo = mix(tealMoss, indigoRock, smoothstep(0.06, 0.36, vElevation));
        albedo = mix(albedo, violetPeak, smoothstep(0.42, 0.88, vElevation));
        albedo *= 0.8 + 0.4 * micro;
        roughness = 0.68;
    } else {
        // ROCKY MOON: cratered lunar regolith, dark mare basins, bright ejecta rims
        vec3 mare = vec3(0.22, 0.23, 0.26);
        vec3 highland = vec3(0.56, 0.57, 0.60);
        vec3 ejecta = vec3(0.76, 0.77, 0.80);
        albedo = mix(mare, highland, smoothstep(-0.12, 0.38, vElevation));
        albedo = mix(albedo, ejecta, smoothstep(0.45, 0.85, vElevation) * micro1);
        albedo *= 0.80 + 0.40 * micro;
        roughness = 0.95;
    }

    // Lighting & shadows
    float ndotl = dot(N, uSunDir);
    float sphereSun = dot(sphereUpWorld, uSunDir);
    float dayMask = smoothstep(-0.14, 0.18, sphereSun);

    // Ring eclipse shadow in planet-local space
    vec3 localSunDir = transpose(uPlanetRot) * uSunDir;
    float rShadow = ringShadow(vUnitDir * (1.0 + max(vElevation, 0.0) * 0.02), localSunDir);

    // Diffuse + warm sunset tint near terminator
    float diffuse = max(ndotl, 0.0) * rShadow * smoothstep(-0.08, 0.06, sphereSun);
    float twilightBand = exp(-pow((sphereSun - 0.02) * 6.0, 2.0));
    vec3 directLight = mix(uSunColor, uSunsetColor * 1.35, twilightBand * 0.65) * 1.35;

    // Specular highlight (ocean sun-glint & ice sheen)
    vec3 H = normalize(uSunDir + viewDir);
    float specExp = mix(12.0, 128.0, 1.0 - roughness);
    float spec = pow(max(dot(N, H), 0.0), specExp) * specularStrength * diffuse;

    // Ocean Fresnel sky reflection
    vec3 fresnelRefl = vec3(0.0);
    if (isOcean) {
        float fresnel = pow(1.0 - max(dot(N, viewDir), 0.0), 4.0);
        vec3 skyRefl = mix(uAtmoColor * 0.55, uSunsetColor * 0.9, twilightBand);
        fresnelRefl = skyRefl * fresnel * (0.18 + 0.82 * dayMask) * 0.85;
    }

    // Hemisphere ambient sky bounce so shadowed canyon walls have rich atmospheric fill
    vec3 ambient = albedo * mix(vec3(0.015, 0.018, 0.028), uAtmoColor * 0.22 + vec3(0.05), dayMask);

    // Night-side city lights (Terran worlds, coastal lowlands)
    if (uHasCityLights > 0.5 && !isOcean && vElevation > 0.004 && vElevation < 0.24 && slope < 0.14) {
        float nightMask = smoothstep(0.08, -0.14, sphereSun);
        if (nightMask > 0.01) {
            float cluster = fbmMicro(vUnitDir * 24.0);
            float grid = noise3(vUnitDir * 210.0) * noise3(vUnitDir * 480.0);
            float city = smoothstep(0.54, 0.78, cluster) * smoothstep(0.24, 0.55, grid);
            vec3 cityCol = mix(vec3(1.0, 0.68, 0.28), vec3(1.0, 0.92, 0.68), micro2);
            emissive += cityCol * city * nightMask * 2.1;
        }
    }

    // Bioluminescent alien flora glowing intensely in dusk & night!
    if (uHasBiolum > 0.5 && !isOcean) {
        float nightBoost = mix(0.25, 2.2, smoothstep(0.22, -0.15, sphereSun));
        float pulse = 0.8 + 0.2 * sin(uTime * 1.4 + vUnitDir.x * 18.0 + vUnitDir.z * 14.0);
        float glow = vBiome * smoothstep(0.25, 0.75, micro1) * nightBoost * pulse;
        vec3 bioCol = mix(vec3(0.06, 0.98, 0.86), vec3(0.56, 0.26, 1.0), micro2);
        emissive += bioCol * glow * 1.4;
    }

    vec3 color = ambient + albedo * directLight * diffuse + directLight * spec + fresnelRefl + emissive;

    // Aerial perspective haze + subtle orbital limb atmospheric scatter
    if (uAtmoDensity > 0.01) {
        // Subtle atmospheric depth: keep foreground & mountain ridges rich and crisp
        float fogFactor = (1.0 - exp(-dist * 0.82 * uAtmoDensity)) * uAtmoBlend;
        float sunForward = pow(max(dot(-viewDir, uSunDir), 0.0), 4.0);
        vec3 hazeCol = mix(uAtmoColor * 0.48, uSunsetColor * 0.98, twilightBand * 0.72 + sunForward * 0.42);
        hazeCol *= (0.04 + 0.78 * dayMask + 0.35 * twilightBand);
        color = mix(color, hazeCol, clamp(fogFactor * 0.48, 0.0, 0.50));

        // Fresnel limb scattering visible from orbit
        float limb = pow(1.0 - max(dot(sphereUpWorld, viewDir), 0.0), 3.6);
        vec3 limbCol = mix(uAtmoColor, uSunsetColor, twilightBand * 0.75);
        color += limbCol * limb * (0.08 + 0.92 * dayMask) * uAtmoDensity * (1.0 - uAtmoBlend * 0.75) * 0.72;
    }

    fragColor = vec4(color, 1.0);
}
"#;

/// Procedural sphere shader for Gas Giants and distant non-focused planets.
pub const DISTANT_PLANET_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aNormal;

uniform mat4 uViewProj;
uniform mat3 uPlanetRot;
uniform vec3 uOffset;
uniform float uRadius;

out vec3 vLocalDir;
out vec3 vNormalWorld;
out vec3 vWorldRel;

void main() {
    vLocalDir = normalize(aPos);
    vNormalWorld = normalize(uPlanetRot * aNormal);
    vec3 rel = uOffset + (uPlanetRot * aPos) * uRadius;
    vWorldRel = rel;
    gl_Position = uViewProj * vec4(rel, 1.0);
}
"#;

pub const DISTANT_PLANET_FS: &str = r#"#version 300 es
precision highp float;

in vec3 vLocalDir;
in vec3 vNormalWorld;
in vec3 vWorldRel;

uniform vec3 uSunDir;
uniform vec3 uSunColor;
uniform vec3 uAccentColor;
uniform vec3 uAtmoColor;
uniform vec3 uSunsetColor;
uniform float uAtmoDensity;
uniform int uArchetype;
uniform float uTime;
uniform float uSeed;

out vec4 fragColor;

float hash31(vec3 p) {
    p = fract(p * 0.1031 + uSeed * 0.00017);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float noise3(vec3 x) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    float n000 = hash31(i + vec3(0,0,0));
    float n100 = hash31(i + vec3(1,0,0));
    float n010 = hash31(i + vec3(0,1,0));
    float n110 = hash31(i + vec3(1,1,0));
    float n001 = hash31(i + vec3(0,0,1));
    float n101 = hash31(i + vec3(1,0,1));
    float n011 = hash31(i + vec3(0,1,1));
    float n111 = hash31(i + vec3(1,1,1));
    return mix(
        mix(mix(n000, n100, f.x), mix(n010, n110, f.x), f.y),
        mix(mix(n001, n101, f.x), mix(n011, n111, f.x), f.y),
        f.z
    );
}

float fbm(vec3 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++) {
        v += a * noise3(p);
        p = p * 2.08 + vec3(3.1, -2.7, 5.4);
        a *= 0.5;
    }
    return v;
}

void main() {
    vec3 N = normalize(vNormalWorld);
    vec3 V = normalize(-vWorldRel);
    vec3 d = normalize(vLocalDir);

    vec3 albedo;
    vec3 emissive = vec3(0.0);

    if (uArchetype == 5) {
        // Swirling banded Gas Giant with zonal jetstreams & Great Storm vortices
        float lat = d.y;
        float bandSpin = uTime * 0.015;
        float cs = cos(bandSpin);
        float sn = sin(bandSpin);
        vec3 dRot = vec3(d.x * cs - d.z * sn, d.y, d.x * sn + d.z * cs);
        vec3 bandDrift = 0.18 * vec3(sin(uTime * 0.015), 0.0, cos(uTime * 0.012));
        float swirl = fbm(vec3(dRot.x * 3.5, dRot.y * 9.0, dRot.z * 3.5) + bandDrift);
        float bands = sin((lat * 14.0 + swirl * 2.2) * 3.14159) * 0.5 + 0.5;
        float fine = fbm(vec3(d.x * 8.0 + swirl * 1.4, d.y * 24.0, d.z * 8.0));

        vec3 lightBand = mix(uAccentColor, vec3(0.96, 0.92, 0.84), 0.45);
        vec3 darkBand = uAccentColor * vec3(0.55, 0.42, 0.36);
        vec3 stormBand = mix(uSunsetColor, uAtmoColor, 0.35);

        albedo = mix(darkBand, lightBand, bands);
        albedo = mix(albedo, stormBand, smoothstep(0.56, 0.84, fine) * 0.48);

        // Great elliptical vortex storm
        vec3 stormCenter = normalize(vec3(0.75, -0.26, 0.60));
        float sd = length((d - stormCenter) * vec3(1.0, 2.2, 1.0));
        float vortex = exp(-sd * sd * 36.0);
        albedo = mix(albedo, uSunsetColor * 1.15, vortex * 0.72);
    } else {
        float cont = fbm(d * 3.2);
        if (uArchetype == 0) {
            albedo = mix(vec3(0.04, 0.16, 0.38), vec3(0.18, 0.42, 0.20), smoothstep(0.46, 0.56, cont));
            albedo = mix(albedo, vec3(0.92, 0.95, 0.99), smoothstep(0.66, 0.85, abs(d.y)));
        } else if (uArchetype == 1) {
            albedo = mix(vec3(0.10, 0.08, 0.09), vec3(0.32, 0.20, 0.16), cont);
            float lava = smoothstep(0.42, 0.32, cont);
            emissive = vec3(1.8, 0.45, 0.08) * lava;
        } else if (uArchetype == 2) {
            albedo = mix(vec3(0.24, 0.56, 0.76), vec3(0.88, 0.95, 1.0), smoothstep(0.35, 0.68, cont));
        } else if (uArchetype == 3) {
            albedo = mix(vec3(0.56, 0.26, 0.14), vec3(0.84, 0.56, 0.32), cont);
        } else if (uArchetype == 4) {
            albedo = mix(vec3(0.06, 0.08, 0.24), vec3(0.14, 0.48, 0.52), smoothstep(0.44, 0.62, cont));
            emissive = vec3(0.08, 0.86, 0.78) * smoothstep(0.58, 0.76, cont) * smoothstep(0.15, -0.25, dot(N, uSunDir));
        } else {
            albedo = mix(vec3(0.28, 0.29, 0.32), vec3(0.64, 0.65, 0.68), cont);
        }
    }

    float ndotl = dot(N, uSunDir);
    float diff = max(ndotl, 0.0);
    float dayMask = smoothstep(-0.15, 0.2, ndotl);
    float twilight = exp(-pow((ndotl - 0.02) * 6.0, 2.0));

    vec3 col = albedo * (0.025 + diff * 1.32) * uSunColor + emissive;
    float limb = pow(1.0 - max(dot(N, V), 0.0), 3.4);
    col += mix(uAtmoColor, uSunsetColor, twilight * 0.75) * limb * (0.08 + 0.92 * dayMask) * uAtmoDensity * 0.95;

    fragColor = vec4(col, 1.0);
}
"#;

/// Animated procedural cloud layer sphere hovering above a planet's terrain.
pub const CLOUD_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aNormal;

uniform mat4 uViewProj;
uniform mat3 uPlanetRot;
uniform vec3 uOffset;
uniform float uRadius;

out vec3 vLocalDir;
out vec3 vNormalWorld;
out vec3 vWorldRel;

void main() {
    vLocalDir = normalize(aPos);
    vNormalWorld = normalize(uPlanetRot * aNormal);
    vec3 rel = uOffset + (uPlanetRot * aPos) * uRadius;
    vWorldRel = rel;
    gl_Position = uViewProj * vec4(rel, 1.0);
}
"#;

pub const CLOUD_FS: &str = r#"#version 300 es
precision highp float;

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

float hash31(vec3 p) {
    p = fract(p * 0.1031 + uSeed * 0.00019);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float noise3(vec3 x) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    float n000 = hash31(i + vec3(0,0,0));
    float n100 = hash31(i + vec3(1,0,0));
    float n010 = hash31(i + vec3(0,1,0));
    float n110 = hash31(i + vec3(1,1,0));
    float n001 = hash31(i + vec3(0,0,1));
    float n101 = hash31(i + vec3(1,0,1));
    float n011 = hash31(i + vec3(0,1,1));
    float n111 = hash31(i + vec3(1,1,1));
    return mix(
        mix(mix(n000, n100, f.x), mix(n010, n110, f.x), f.y),
        mix(mix(n001, n101, f.x), mix(n011, n111, f.x), f.y),
        f.z
    );
}

float fbm(vec3 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++) {
        v += a * noise3(p);
        p = p * 2.1 + vec3(1.7, -2.3, 3.1);
        a *= 0.5;
    }
    return v;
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
"#;

/// Outer atmospheric halo shell (rendered back-face culled or front-face culled for lush Rayleigh glow).
pub const ATMO_HALO_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aNormal;

uniform mat4 uViewProj;
uniform vec3 uOffset;
uniform float uRadius;

out vec3 vNormalWorld;
out vec3 vWorldRel;

void main() {
    vNormalWorld = normalize(aNormal);
    vec3 rel = uOffset + aPos * uRadius;
    vWorldRel = rel;
    gl_Position = uViewProj * vec4(rel, 1.0);
}
"#;

pub const ATMO_HALO_FS: &str = r#"#version 300 es
precision highp float;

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
"#;

/// Multi-band planetary rings with Cassini divisions, fine ice sparkle, and analytical planet shadow eclipse!
pub const RING_VS: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 aPos;
layout(location = 1) in vec2 aUv;

uniform mat4 uViewProj;
uniform mat3 uPlanetRot;
uniform vec3 uOffset;
uniform float uScale;

out vec3 vLocalPos;
out vec2 vUv;

void main() {
    vLocalPos = aPos;
    vUv = aUv;
    vec3 rel = uOffset + (uPlanetRot * aPos) * uScale;
    gl_Position = uViewProj * vec4(rel, 1.0);
}
"#;

pub const RING_FS: &str = r#"#version 300 es
precision highp float;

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
"#;

/// HDR Post-Processing: Bright-pass extraction for Bloom.
pub const BLOOM_BRIGHT_FS: &str = r#"#version 300 es
precision highp float;

in vec2 vUv;
uniform sampler2D uScene;
uniform float uThreshold;

out vec4 fragColor;

void main() {
    vec3 col = texture(uScene, vUv).rgb;
    float lum = dot(col, vec3(0.2126, 0.7152, 0.0722));
    float soft = smoothstep(uThreshold * 0.75, uThreshold * 1.6, lum);
    fragColor = vec4(col * soft, 1.0);
}
"#;

/// Separable 9-tap Gaussian blur pass.
pub const BLOOM_BLUR_FS: &str = r#"#version 300 es
precision highp float;

in vec2 vUv;
uniform sampler2D uTex;
uniform vec2 uDir;

out vec4 fragColor;

void main() {
    const float W[5] = float[5](0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    vec3 res = texture(uTex, vUv).rgb * W[0];
    for (int i = 1; i < 5; i++) {
        vec2 off = uDir * float(i) * 1.65;
        res += texture(uTex, vUv + off).rgb * W[i];
        res += texture(uTex, vUv - off).rgb * W[i];
    }
    fragColor = vec4(res, 1.0);
}
"#;

/// Final ACES Filmic Tone Mapping + Bloom Composite + Subtle Cinematic Vignette.
pub const COMPOSITE_FS: &str = r#"#version 300 es
precision highp float;

in vec2 vUv;
uniform sampler2D uScene;
uniform sampler2D uBloom;
uniform float uExposure;
uniform float uBloomStrength;

out vec4 fragColor;

vec3 acesFilm(vec3 x) {
    const float a = 2.51;
    const float b = 0.03;
    const float c = 2.43;
    const float d = 0.59;
    const float e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

void main() {
    vec3 scene = texture(uScene, vUv).rgb;
    vec3 bloom = texture(uBloom, vUv).rgb;

    vec3 hdr = (scene + bloom * uBloomStrength) * uExposure;
    vec3 mapped = acesFilm(hdr);

    // Subtle cinematic edge vignette
    vec2 centered = vUv * 2.0 - 1.0;
    float vig = 1.0 - dot(centered, centered) * 0.14;
    mapped *= clamp(vig, 0.72, 1.0);

    // Linear to sRGB
    vec3 srgb = pow(max(mapped, vec3(0.0)), vec3(1.0 / 2.2));
    fragColor = vec4(srgb, 1.0);
}
"#;
