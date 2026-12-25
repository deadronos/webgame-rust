layout(location = 0) in vec3 aDir;
layout(location = 1) in vec3 aColor;
layout(location = 2) in float aSize;
layout(location = 3) in float aBrightness;

uniform mat4 uViewProjNoTrans;
uniform float uAlpha;
uniform float uPointClamp;
uniform float uTime;

out vec3 vColor;
out float vBrightness;

void main() {
    vec4 clip = uViewProjNoTrans * vec4(aDir, 1.0);
    gl_Position = vec4(clip.xy, clip.w * 0.9998, clip.w);
    gl_PointSize = clamp(aSize * 1.65, 1.1, uPointClamp);

    float twinkle = 0.82 + 0.18 * sin(uTime * 3.1 + dot(aDir, vec3(71.3, 113.7, 53.9)));
    vColor = aColor;
    vBrightness = aBrightness * uAlpha * twinkle;
}
