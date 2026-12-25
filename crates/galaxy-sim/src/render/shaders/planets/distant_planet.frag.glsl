in vec3 vLocalDir;
in vec3 vNormalWorld;
in vec3 vWorldRel;

uniform vec3 uSunDir;
uniform vec3 uSunColor;
uniform mat3 uPlanetRot;

out vec4 fragColor;

// Lower-frequency 5-octave FBM for distant/non-focused planets and gas giants
// (the near terrain shader uses 4-octave high-frequency micro wrappers instead).
float fbmMacro(vec3 p) {
    return fbmCore(p, 5, 2.08, vec3(3.1, -2.7, 5.4), uSeed * 0.00017);
}

float ridgedMacro(vec3 p) {
    float n = fbmMacro(p);
    return 1.0 - abs(2.0 * n - 1.0);
}

// Broad-scale procedural geology for non-focused bodies. It mirrors the near
// surface branching thresholds using lower-frequency noise so the shared
// planetSurfaceColor palette lands on the same macro features from orbit.
PlanetSurfaceSample macroSurfaceSample(vec3 d) {
    PlanetSurfaceSample s;
    s.lat = abs(d.y);
    s.broad = fbmMacro(d * 7.0 + vec3(1.3, -2.1, 0.7));
    s.grain = fbmMacro(d * 14.0 + vec3(-2.4, 1.1, 3.3));
    s.tint = fbmMacro(d * 21.0 + vec3(0.8, 3.7, -1.9));
    s.elevation = 0.0;
    s.biome = 0.5;
    s.slope = 0.0;

    if (uArchetype == 0) {
        // TERRAN: warped continents + alpine ridges, shifted by the authored sea level.
        float warp = fbmMacro(d * 1.6 + vec3(3.1, 1.7, -2.4));
        float cont = fbmMacro(d * 2.1 + vec3(warp, -warp, warp * 0.7) * 0.8);
        float ridge = ridgedMacro(d * 6.5 + vec3(1.4, -0.8, 2.2));
        float land = (cont - 0.48) * 2.0;
        float peaks = ridge * ridge * 0.62 * smoothstep(-0.08, 0.24, land);
        s.elevation = clamp(land * 0.55 + peaks - uSeaLevel, -0.65, 1.45);
        s.biome = fbmMacro(d * 3.8 + vec3(-1.1, 2.8, -1.6));
        s.slope = clamp((ridge - 0.56) * 1.35, 0.0, 0.45);
    } else if (uArchetype == 1) {
        // VOLCANIC: ridged basalt highlands with hot low fissures (biome = heat).
        float warp = fbmMacro(d * 2.0 + vec3(4.1, -1.7, 2.3));
        float cont = fbmMacro(d * 2.5 + vec3(warp, warp * 0.6, -warp) * 0.7);
        float ridge = ridgedMacro(d * 7.0 + vec3(-0.7, 1.9, 2.6));
        s.elevation = clamp((cont - 0.5) * 1.7 + ridge * ridge * 0.45 - 0.10, -0.35, 1.35);
        s.biome = smoothstep(0.28, 0.02, s.elevation);
        s.slope = clamp((ridge - 0.50) * 1.25, 0.0, 0.55);
    } else if (uArchetype == 2) {
        // GLACIAL: fractured ice plates and raised ridges, shifted by sea level.
        float warp = fbmMacro(d * 1.8 + vec3(-2.2, 3.1, 1.4));
        float plates = fbmMacro(d * 2.4 + vec3(warp, -warp, warp) * 0.5);
        float ridge = ridgedMacro(d * 8.0 + vec3(2.6, 0.9, -1.8));
        s.elevation = clamp((plates - 0.5) * 1.6 + ridge * 0.35 - uSeaLevel, -0.5, 1.25);
        s.biome = fbmMacro(d * 8.0 + vec3(-1.5, 2.2, 3.1));
        s.slope = clamp((ridge - 0.55) * 1.3, 0.0, 0.45);
    } else if (uArchetype == 3) {
        // DESERT: stepped sandstone plateaus and canyons.
        float warp = fbmMacro(d * 2.0 + vec3(2.4, -1.6, 3.3));
        float plate = fbmMacro(d * 2.6 + vec3(warp, warp * 0.5, -warp) * 0.7);
        float ridge = ridgedMacro(d * 5.5 + vec3(-1.3, 0.8, 2.1));
        s.elevation = clamp((plate - 0.5) * 1.7 + ridge * 0.25 + 0.20, -0.45, 1.3);
        s.biome = sin(s.elevation * 14.0) * 0.5 + 0.5;
        s.slope = clamp((ridge - 0.55) * 1.3, 0.0, 0.45);
    } else if (uArchetype == 4) {
        // BIOLUMINESCENT: archipelagos with bioluminescent lowlands/coastlines.
        float warp = fbmMacro(d * 1.8 + vec3(-3.2, 1.4, 2.6));
        float arch = fbmMacro(d * 2.3 + vec3(warp, warp * 0.7, -warp) * 0.8);
        float ridge = ridgedMacro(d * 6.5 + vec3(1.9, -2.2, 0.7));
        s.elevation = clamp((arch - 0.5) * 1.8 + ridge * 0.32 - uSeaLevel, -0.55, 1.35);
        float veins = ridgedMacro(d * 12.0 + vec3(-1.4, 2.7, 0.9));
        s.biome = smoothstep(0.55, 0.90, veins)
            * smoothstep(0.45, 0.02, s.elevation)
            * smoothstep(-0.18, 0.02, s.elevation);
        s.slope = clamp((ridge - 0.55) * 1.3, 0.0, 0.45);
    } else {
        // ROCKY MOON: highlands, mare basins, and cratered relief.
        float highlands = fbmMacro(d * 2.4 + vec3(1.8, -2.5, 0.6));
        float craters = fbmMacro(d * 9.0 + vec3(-2.1, 1.3, 2.8));
        s.elevation = clamp((highlands - 0.5) * 1.5 + (craters - 0.5) * 0.35 + 0.15, -0.5, 1.2);
        s.biome = fbmMacro(d * 5.0 + vec3(-1.8, 2.4, 3.1));
        s.slope = 0.0;
    }
    return s;
}

void main() {
    vec3 N = normalize(vNormalWorld);
    vec3 V = normalize(-vWorldRel);
    vec3 d = normalize(vLocalDir);

    float sphereSun = dot(N, uSunDir);
    float dayMask = planetDayMask(sphereSun);
    float twilight = planetTwilight(sphereSun);
    vec3 localSunDir = transpose(uPlanetRot) * uSunDir;
    float ringShade = planetRingShadow(d, localSunDir);

    vec3 albedo;
    vec3 emissive = vec3(0.0);
    float roughness = 0.85;
    float specularStrength = 0.08;
    bool isOcean = false;

    if (uArchetype == 5) {
        // Swirling banded Gas Giant with zonal jetstreams & Great Storm vortices
        float bandSpin = uTime * 0.015;
        float cs = cos(bandSpin);
        float sn = sin(bandSpin);
        vec3 dRot = vec3(d.x * cs - d.z * sn, d.y, d.x * sn + d.z * cs);
        vec3 bandDrift = 0.18 * vec3(sin(uTime * 0.015), 0.0, cos(uTime * 0.012));
        float swirl = fbmMacro(vec3(dRot.x * 3.5, dRot.y * 9.0, dRot.z * 3.5) + bandDrift);
        float bands = sin((d.y * 14.0 + swirl * 2.2) * 3.14159) * 0.5 + 0.5;
        float fine = fbmMacro(vec3(d.x * 8.0 + swirl * 1.4, d.y * 24.0, d.z * 8.0));

        // Great elliptical vortex storm
        vec3 stormCenter = normalize(vec3(0.75, -0.26, 0.60));
        float sd = length((d - stormCenter) * vec3(1.0, 2.2, 1.0));
        float vortex = exp(-sd * sd * 36.0);
        albedo = planetGasGiantColor(bands, fine, vortex);
    } else {
        PlanetSurfaceSample surfaceSample = macroSurfaceSample(d);
        PlanetSurface surface = planetSurfaceColor(surfaceSample);
        albedo = surface.albedo;
        roughness = surface.roughness;
        specularStrength = surface.specularStrength;
        isOcean = surface.ocean > 0.5;

        // Glowing volcanic magma fissures (shared emissive + roughness response).
        if (uHasLava > 0.5) {
            vec3 lavaDrift = 1.5 * vec3(sin(uTime * 0.04), cos(uTime * 0.04), sin(uTime * 0.04));
            float crust = smoothstep(0.20, 0.68, fbmMacro(d * 16.0 + lavaDrift));
            LavaEmission lava = planetLavaEmission(surfaceSample.elevation, surfaceSample.biome, surfaceSample.broad, crust);
            emissive += lava.emissive;
            roughness = mix(roughness, 0.28, lava.mask);
        }

        // Night-side city lights (shared macro clusters/grid, lower frequency than near).
        if (uHasCityLights > 0.5 && !isOcean && surfaceSample.elevation > 0.004 && surfaceSample.elevation < 0.24 && surfaceSample.slope < 0.14) {
            float nightMask = smoothstep(0.08, -0.14, sphereSun);
            if (nightMask > 0.01) {
                float cluster = fbmMacro(d * 8.0 + vec3(2.6, -1.2, 0.9));
                float grid = fbmMacro(d * 18.0 + vec3(-0.8, 2.5, -1.7))
                    * fbmMacro(d * 36.0 + vec3(1.9, 0.6, 2.8));
                emissive += planetCityLightsEmissive(surfaceSample.elevation, surfaceSample.slope, isOcean, sphereSun, cluster, grid, surfaceSample.tint);
            }
        }

        // Bioluminescent lowlands/coastlines glow in dusk & night.
        if (uHasBiolum > 0.5 && !isOcean) {
            emissive += planetBiolumEmissive(surfaceSample.biome, isOcean, sphereSun, d, surfaceSample.broad, surfaceSample.tint);
        }
    }

    // Shared lighting, ring shadow, specular/fresnel, and atmospheric limb treatment.
    float diffuse = planetDiffuse(dot(N, uSunDir), ringShade, sphereSun);
    vec3 directLight = planetDirectLight(twilight, uSunColor);
    float spec = planetSpecular(N, V, uSunDir, roughness, specularStrength, diffuse);
    vec3 fresnelRefl = vec3(0.0);
    if (isOcean) {
        fresnelRefl = planetOceanFresnel(N, V, dayMask, twilight);
    }
    vec3 color = planetAmbientLight(albedo, dayMask)
        + albedo * directLight * diffuse
        + directLight * spec
        + fresnelRefl
        + emissive
        + planetLimbScatter(N, V, dayMask, twilight, 0.0);

    fragColor = vec4(color, 1.0);
}
