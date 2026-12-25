in vec2 vUv;

uniform mat4 uInvViewProj;
uniform vec3 uSunDir;
uniform vec3 uPlanetUp;
uniform vec3 uAtmoColor;
uniform vec3 uSunsetColor;
uniform float uAtmoBlend;     // 0 in space, 1 at planet surface
uniform float uAtmoDensity;
uniform float uGalaxyBgFade;  // subtle Milky Way band visibility in system view
uniform float uSkyDetail;     // 0..1 quality detail -> 1..4 FBM octaves (1 = authored look)

out vec4 fragColor;

// Per-material FBM parameters: 4 octaves at full detail, 2.07 lacunarity, fixed axis offset.
float fbm3(vec3 p) {
    int octaves = 1 + int(floor(clamp(uSkyDetail, 0.0, 1.0) * 3.0 + 0.5));
    return fbmCore4(p, octaves, 2.07, vec3(13.1, 7.7, -5.3), 0.0);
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
