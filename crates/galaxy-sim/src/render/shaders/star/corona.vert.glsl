const vec2 QUAD[6] = vec2[6](
    vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
    vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0)
);

uniform mat4 uViewProj;
uniform vec3 uOffset;
uniform vec3 uCamRight;
uniform vec3 uCamUp;
uniform float uSize;

out vec2 vUv;

void main() {
    vec2 q = QUAD[gl_VertexID];
    vUv = q;
    vec3 world = uOffset + (uCamRight * q.x + uCamUp * q.y) * uSize;
    gl_Position = uViewProj * vec4(world, 1.0);
}
