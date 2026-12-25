layout(location = 0) in vec3 aPos;

uniform mat4 uViewProj;
uniform vec3 uCenterOffset;

void main() {
    gl_Position = uViewProj * vec4(uCenterOffset + aPos, 1.0);
}
