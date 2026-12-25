// Shared planetary material block, palette slots, and surface/lighting model.
//
// Included verbatim once by both the focused near-surface terrain shader
// (`terrain/terrain.frag.glsl`) and the distant/non-focused planet shader
// (`planets/distant_planet.frag.glsl`). Palette values and uniform names are
// single-sourced in `render/materials.rs`; both shaders therefore shade a world
// with the same authored colors, emissive features, roughness, ring shadows, and
// atmospheric limb treatment regardless of focus mode.

uniform int uArchetype;        // 0=Terran, 1=Volcanic, 2=Glacial, 3=Desert, 4=Biolum, 5=Gas, 6=Moon
uniform float uTime;           // wrapped world clock (per-draw, uploaded by the renderer)
uniform float uSeed;

uniform float uHasOcean;
uniform vec3 uOceanDeep;
uniform vec3 uOceanShallow;
uniform float uSeaLevel;

uniform vec3 uAtmoColor;
uniform vec3 uSunsetColor;
uniform float uAtmoDensity;

uniform float uHasCityLights;
uniform float uHasLava;
uniform float uHasBiolum;
uniform float uHasRings;
uniform float uRingInner;
uniform float uRingOuter;

// Per-archetype surface palette slots (single-sourced in render/materials.rs).
uniform vec3 uMatBase;
uniform vec3 uMatMid;
uniform vec3 uMatHigh;
uniform vec3 uMatAccent;
uniform vec3 uMatRock;
uniform vec3 uMatCliff;
uniform vec3 uMatCap;
uniform vec3 uMatFoam;
uniform vec3 uCityWarm;
uniform vec3 uCityCool;
uniform vec3 uMagmaHot;
uniform vec3 uMagmaBright;
uniform vec3 uBioCyan;
uniform vec3 uBioViolet;

struct PlanetSurfaceSample {
    float elevation; // signed relief relative to the archetype's sea/datum reference
    float biome;
    float slope;     // 0 = flat, 1 = vertical (terrain) or macro ridge proxy (distant)
    float grain;     // fine detail [0, 1]
    float broad;     // broad detail [0, 1]
    float tint;      // secondary detail/color mix [0, 1]
    float lat;       // |unit direction y| latitude proxy
};

struct PlanetSurface {
    vec3 albedo;
    float roughness;
    float specularStrength;
    float ocean; // 1.0 for ocean fragments, 0.0 otherwise
};

struct LavaEmission {
    vec3 emissive;
    float mask;
};

PlanetSurface planetSurfaceColor(PlanetSurfaceSample s) {
    PlanetSurface result;
    result.albedo = vec3(0.5);
    result.roughness = 0.85;
    result.specularStrength = 0.08;
    result.ocean = 0.0;

    bool isOcean = (uHasOcean > 0.5 && s.elevation < 0.0);
    if (isOcean) {
        float depth = clamp(-s.elevation * 4.5, 0.0, 1.0);
        result.albedo = mix(uOceanShallow, uOceanDeep, pow(depth, 0.58));
        float foam = smoothstep(-0.014, 0.0, s.elevation) * smoothstep(0.35, 0.72, s.broad);
        result.albedo = mix(result.albedo, uMatFoam, foam * 0.65);
        result.ocean = 1.0;
        result.roughness = 0.14;
        result.specularStrength = 0.85;
    } else if (uArchetype == 0) {
        // TERRAN: beaches, lush forests, golden steppes, granite cliffs, snow-capped alpine peaks
        vec3 veg = mix(uMatMid, mix(uMatHigh, uMatAccent, s.biome), smoothstep(0.18, 0.72, s.biome));
        result.albedo = mix(uMatBase, veg, smoothstep(0.012, 0.065, s.elevation));
        result.albedo = mix(result.albedo, uMatRock, smoothstep(0.22, 0.48, s.elevation));
        result.albedo = mix(result.albedo, uMatCliff, smoothstep(0.05, 0.22, s.slope));

        float snowLine = 0.36 - s.lat * 0.28 + (s.grain - 0.5) * 0.06;
        float snowMask = smoothstep(snowLine, snowLine + 0.12, s.elevation + s.lat * 0.12)
            * (1.0 - smoothstep(0.20, 0.46, s.slope));
        result.albedo = mix(result.albedo, uMatCap, snowMask);
        result.albedo *= 0.82 + 0.36 * s.grain;
        result.roughness = mix(0.88, 0.38, snowMask);
    } else if (uArchetype == 1) {
        // VOLCANIC: charred obsidian basalt, sulfur ridges, glowing HDR magma fissures
        result.albedo = mix(uMatBase, uMatMid, smoothstep(0.1, 0.65, s.elevation));
        result.albedo = mix(result.albedo, uMatAccent, smoothstep(0.45, 0.85, s.broad) * smoothstep(0.15, 0.55, s.slope));
        result.albedo *= 0.78 + 0.42 * s.grain;
    } else if (uArchetype == 2) {
        // GLACIAL: fractured sapphire ice shelves, crystalline snow ridges, turquoise sub-surface glow
        result.albedo = mix(uMatBase, uMatMid, smoothstep(-0.08, 0.28, s.elevation));
        result.albedo = mix(result.albedo, uMatCap, smoothstep(0.22, 0.62, s.elevation) * (1.0 - s.slope * 0.65));
        result.albedo = mix(result.albedo, uMatAccent, smoothstep(0.14, 0.42, s.slope));
        result.albedo *= 0.85 + 0.30 * s.grain;
        result.roughness = mix(0.24, 0.48, s.grain);
        result.specularStrength = 0.55;
    } else if (uArchetype == 3) {
        // DESERT: terraced red sandstone strata, ochre dunes, dusty dark canyon rock
        float bands = sin(s.elevation * 38.0 + s.broad * 4.0) * 0.5 + 0.5;
        result.albedo = mix(uMatBase, uMatMid, bands);
        result.albedo = mix(result.albedo, uMatAccent, smoothstep(0.10, 0.38, s.slope));
        result.albedo = mix(result.albedo, uMatCap, smoothstep(0.45, 0.85, s.elevation) * (1.0 - s.slope));
        result.albedo *= 0.82 + 0.36 * s.grain;
        result.roughness = 0.90;
    } else if (uArchetype == 4) {
        // BIOLUMINESCENT: dark obsidian/indigo alien ridges + glowing cyan/violet canyons
        result.albedo = mix(uMatBase, uMatMid, smoothstep(0.06, 0.36, s.elevation));
        result.albedo = mix(result.albedo, uMatAccent, smoothstep(0.42, 0.88, s.elevation));
        result.albedo *= 0.8 + 0.4 * s.grain;
        result.roughness = 0.68;
    } else {
        // ROCKY MOON: cratered lunar regolith, dark mare basins, bright ejecta rims
        result.albedo = mix(uMatBase, uMatMid, smoothstep(-0.12, 0.38, s.elevation));
        result.albedo = mix(result.albedo, uMatCap, smoothstep(0.45, 0.85, s.elevation) * s.broad);
        result.albedo *= 0.80 + 0.40 * s.grain;
        result.roughness = 0.95;
    }
    return result;
}

LavaEmission planetLavaEmission(float elevation, float biome, float broad, float crust) {
    LavaEmission result;
    result.emissive = vec3(0.0);
    result.mask = 0.0;
    if (uHasLava < 0.5) return result;

    float pulse = 0.84 + 0.16 * sin(uTime * 2.1 + broad * 14.0);
    float lavaMask = smoothstep(0.28, 0.04, elevation) + biome * smoothstep(0.42, 0.10, elevation) * 0.75;
    result.mask = clamp(lavaMask, 0.0, 1.0);
    vec3 magmaCol = mix(uMagmaHot, uMagmaBright, crust * pulse);
    result.emissive = magmaCol * result.mask * 2.1;
    return result;
}

vec3 planetCityLightsEmissive(float elevation, float slope, bool isOcean, float sphereSun, float cluster, float grid, float tint) {
    if (uHasCityLights < 0.5 || isOcean || elevation <= 0.004 || elevation >= 0.24 || slope >= 0.14) {
        return vec3(0.0);
    }
    float nightMask = smoothstep(0.08, -0.14, sphereSun);
    if (nightMask <= 0.01) return vec3(0.0);
    float city = smoothstep(0.54, 0.78, cluster) * smoothstep(0.24, 0.55, grid);
    vec3 cityCol = mix(uCityWarm, uCityCool, tint);
    return cityCol * city * nightMask * 2.1;
}

vec3 planetBiolumEmissive(float biome, bool isOcean, float sphereSun, vec3 dir, float broad, float tint) {
    if (uHasBiolum < 0.5 || isOcean) return vec3(0.0);
    float nightBoost = mix(0.25, 2.2, smoothstep(0.22, -0.15, sphereSun));
    float pulse = 0.8 + 0.2 * sin(uTime * 1.4 + dir.x * 18.0 + dir.z * 14.0);
    float glow = biome * smoothstep(0.25, 0.75, broad) * nightBoost * pulse;
    vec3 bioCol = mix(uBioCyan, uBioViolet, tint);
    return bioCol * glow * 1.4;
}

vec3 planetGasGiantColor(float bands, float fine, float vortex) {
    vec3 col = mix(uMatBase, uMatMid, bands);
    col = mix(col, uMatAccent, smoothstep(0.56, 0.84, fine) * 0.48);
    return mix(col, uMatCap, vortex * 0.72);
}

float planetRingShadow(vec3 localPos, vec3 localSunDir) {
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

float planetDayMask(float sphereSun) {
    return smoothstep(-0.14, 0.18, sphereSun);
}

float planetTwilight(float sphereSun) {
    return exp(-pow((sphereSun - 0.02) * 6.0, 2.0));
}

vec3 planetDirectLight(float twilight, vec3 sunColor) {
    return mix(sunColor, uSunsetColor * 1.35, twilight * 0.65) * 1.35;
}

vec3 planetAmbientLight(vec3 albedo, float dayMask) {
    return albedo * mix(vec3(0.015, 0.018, 0.028), uAtmoColor * 0.22 + vec3(0.05), dayMask);
}

float planetDiffuse(float ndotl, float ringShadow, float sphereSun) {
    return max(ndotl, 0.0) * ringShadow * smoothstep(-0.08, 0.06, sphereSun);
}

float planetSpecular(vec3 N, vec3 viewDir, vec3 sunDir, float roughness, float specularStrength, float diffuse) {
    vec3 H = normalize(sunDir + viewDir);
    float specExp = mix(12.0, 128.0, 1.0 - roughness);
    return pow(max(dot(N, H), 0.0), specExp) * specularStrength * diffuse;
}

vec3 planetOceanFresnel(vec3 N, vec3 viewDir, float dayMask, float twilight) {
    float fresnel = pow(1.0 - max(dot(N, viewDir), 0.0), 4.0);
    vec3 skyRefl = mix(uAtmoColor * 0.55, uSunsetColor * 0.9, twilight);
    return skyRefl * fresnel * (0.18 + 0.82 * dayMask) * 0.85;
}

vec3 planetLimbScatter(vec3 sphereUp, vec3 viewDir, float dayMask, float twilight, float atmoBlend) {
    if (uAtmoDensity <= 0.01) return vec3(0.0);
    float limb = pow(1.0 - max(dot(sphereUp, viewDir), 0.0), 3.6);
    vec3 limbCol = mix(uAtmoColor, uSunsetColor, twilight * 0.75);
    return limbCol * limb * (0.08 + 0.92 * dayMask) * uAtmoDensity * (1.0 - atmoBlend * 0.75) * 0.72;
}
