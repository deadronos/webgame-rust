in vec3 vNormalWorld;
in vec3 vUnitDir;
in vec3 vWorldRelCam;
in float vElevation;
in float vBiome;

uniform vec3 uSunDir;
uniform vec3 uSunColor;
uniform vec3 uPlanetCenterRelCam;
uniform mat3 uPlanetRot;
uniform float uAtmoBlend;      // aerial perspective intensity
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
    return fbmCore4(p, octaves, 2.13, vec3(4.2, -3.1, 2.7), uSeed * 0.00013);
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

    // Shared material surface: palette, ocean/foam, snow, roughness, specular.
    PlanetSurfaceSample surfaceSample;
    surfaceSample.elevation = vElevation;
    surfaceSample.biome = vBiome;
    surfaceSample.slope = slope;
    surfaceSample.grain = micro;
    surfaceSample.broad = micro1;
    surfaceSample.tint = micro2;
    surfaceSample.lat = lat;
    PlanetSurface surface = planetSurfaceColor(surfaceSample);
    vec3 albedo = surface.albedo;
    float roughness = surface.roughness;
    float specularStrength = surface.specularStrength;
    bool isOcean = surface.ocean > 0.5;

    if (isOcean) {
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
    }

    float sphereSun = dot(sphereUpWorld, uSunDir);
    vec3 emissive = vec3(0.0);

    // Glowing volcanic magma fissures (shared emissive + roughness response).
    if (uHasLava > 0.5) {
        vec3 lavaDrift = 1.5 * vec3(sin(uTime * 0.04), cos(uTime * 0.04), sin(uTime * 0.04));
        float crust = smoothstep(0.20, 0.68, fbmMicro(vUnitDir * 130.0 + lavaDrift));
        LavaEmission lava = planetLavaEmission(vElevation, vBiome, micro1, crust);
        emissive += lava.emissive;
        roughness = mix(roughness, 0.28, lava.mask);
    }

    // Night-side city lights (Terran worlds, coastal lowlands).
    if (uHasCityLights > 0.5 && !isOcean && vElevation > 0.004 && vElevation < 0.24 && slope < 0.14) {
        float nightMask = smoothstep(0.08, -0.14, sphereSun);
        if (nightMask > 0.01) {
            float cluster = fbmMicro(vUnitDir * 24.0);
            float grid = terrainNoise3(vUnitDir * 210.0) * terrainNoise3(vUnitDir * 480.0);
            emissive += planetCityLightsEmissive(vElevation, slope, isOcean, sphereSun, cluster, grid, micro2);
        }
    }

    // Bioluminescent alien flora glowing intensely in dusk & night!
    if (uHasBiolum > 0.5 && !isOcean) {
        emissive += planetBiolumEmissive(vBiome, isOcean, sphereSun, vUnitDir, micro1, micro2);
    }

    // Lighting & shadows (shared model with the distant planet shader)
    float dayMask = planetDayMask(sphereSun);
    float twilight = planetTwilight(sphereSun);
    vec3 localSunDir = transpose(uPlanetRot) * uSunDir;
    float rShadow = planetRingShadow(vUnitDir * (1.0 + max(vElevation, 0.0) * 0.02), localSunDir);
    float diffuse = planetDiffuse(dot(N, uSunDir), rShadow, sphereSun);
    vec3 directLight = planetDirectLight(twilight, uSunColor);
    float spec = planetSpecular(N, viewDir, uSunDir, roughness, specularStrength, diffuse);

    vec3 fresnelRefl = vec3(0.0);
    if (isOcean) {
        fresnelRefl = planetOceanFresnel(N, viewDir, dayMask, twilight);
    }

    // Hemisphere ambient sky bounce so shadowed canyon walls have rich atmospheric fill
    vec3 ambient = planetAmbientLight(albedo, dayMask);
    vec3 color = ambient + albedo * directLight * diffuse + directLight * spec + fresnelRefl + emissive;

    // Aerial perspective haze + subtle orbital limb atmospheric scatter
    if (uAtmoDensity > 0.01) {
        // Subtle atmospheric depth: keep foreground & mountain ridges rich and crisp
        float fogFactor = (1.0 - exp(-dist * 0.82 * uAtmoDensity)) * uAtmoBlend;
        float sunForward = pow(max(dot(-viewDir, uSunDir), 0.0), 4.0);
        vec3 hazeCol = mix(uAtmoColor * 0.48, uSunsetColor * 0.98, twilight * 0.72 + sunForward * 0.42);
        hazeCol *= (0.04 + 0.78 * dayMask + 0.35 * twilight);
        color = mix(color, hazeCol, clamp(fogFactor * 0.48, 0.0, 0.50));

        // Fresnel limb scattering visible from orbit
        color += planetLimbScatter(sphereUpWorld, viewDir, dayMask, twilight, uAtmoBlend);
    }

    fragColor = vec4(color, uAlpha);
}
