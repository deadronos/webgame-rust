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
