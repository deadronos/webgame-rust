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

// Per-material FBM parameters: 5 octaves seeded by the planet seed.
float fbm(vec3 p) {
    return fbmCore(p, 5, 2.08, vec3(3.1, -2.7, 5.4), uSeed * 0.00017);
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

    // Night-side city lights persist on the distant sphere so emissive detail never pops in
    // when the near terrain path takes over.
    if (uArchetype == 0) {
        float nightMask = smoothstep(0.10, -0.16, ndotl);
        if (nightMask > 0.01) {
            float cluster = fbm(d * 6.8);
            float grid = fbm(d * 21.0);
            float city = smoothstep(0.56, 0.80, cluster) * smoothstep(0.24, 0.55, grid);
            float warm = smoothstep(0.25, 0.75, fbm(d * 13.0));
            vec3 cityCol = mix(vec3(1.0, 0.68, 0.28), vec3(1.0, 0.92, 0.68), warm);
            emissive += cityCol * city * nightMask * 2.0;
        }
    }

    vec3 col = albedo * (0.025 + diff * 1.32) * uSunColor + emissive;
    float limb = pow(1.0 - max(dot(N, V), 0.0), 3.4);
    col += mix(uAtmoColor, uSunsetColor, twilight * 0.75) * limb * (0.08 + 0.92 * dayMask) * uAtmoDensity * 0.95;

    fragColor = vec4(col, 1.0);
}
