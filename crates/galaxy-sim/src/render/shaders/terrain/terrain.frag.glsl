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
uniform float uTerrainDetail; // 0..1 quality detail -> 1..4 FBM octaves (1 = authored look)
uniform float uTerrainBump;   // >0.5 evaluates finite-difference micro-normal relief
uniform float uAlpha;          // near/far LOD crossfade opacity (1.0 when fully near)

out vec4 fragColor;

// Per-material noise/FBM parameters: up to 4 octaves seeded by the planet seed.
float terrainNoise3(vec3 x) {
    return noise3Seed(x, uSeed * 0.00013);
}

float fbmMicro(vec3 p) {
    int octaves = 1 + int(floor(clamp(uTerrainDetail, 0.0, 1.0) * 3.0 + 0.5));
    return fbmCore(p, octaves, 2.13, vec3(4.2, -3.1, 2.7), uSeed * 0.00013);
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
    if (uTerrainBump > 0.5 && (uHasOcean < 0.5 || vElevation >= 0.0)) {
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
        float wA = terrainNoise3(wp1) - 0.5;
        float wB = terrainNoise3(wp2) - 0.5;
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
            float grid = terrainNoise3(vUnitDir * 210.0) * terrainNoise3(vUnitDir * 480.0);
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

    fragColor = vec4(color, uAlpha);
}
