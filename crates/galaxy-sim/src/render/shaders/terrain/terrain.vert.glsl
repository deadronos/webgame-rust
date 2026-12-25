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
