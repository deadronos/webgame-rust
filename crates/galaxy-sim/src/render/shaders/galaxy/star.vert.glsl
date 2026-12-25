layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aColor;
layout(location = 2) in float aSize;
layout(location = 3) in float aBrightness;

uniform mat4 uViewProj;
uniform vec3 uCamPos;
uniform float uPointScale;
uniform float uPointClamp;
uniform float uAlpha;
uniform float uTime;

out vec3 vColor;
out float vBrightness;
out float vTwinkle;

void main() {
    vec3 rel = aPos - uCamPos;
    vec4 clip = uViewProj * vec4(rel, 1.0);
    gl_Position = clip;

    float dist = max(length(rel), 1.0);
    float ps = (aSize * uPointScale) / pow(dist * 0.000045 + 0.35, 0.72);
    gl_PointSize = clamp(ps, 1.0, uPointClamp);

    float twinkle = 0.88 + 0.12 * sin(uTime * 2.4 + dot(aPos, vec3(0.013, 0.027, 0.019)));
    vColor = aColor;
    vBrightness = aBrightness * uAlpha;
    vTwinkle = twinkle;
}
