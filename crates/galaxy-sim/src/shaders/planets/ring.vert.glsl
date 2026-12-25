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
