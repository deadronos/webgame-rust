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
