layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aColor;
layout(location = 2) in float aRadius;
layout(location = 3) in float aOpacity;
layout(location = 4) in float aSeed;

uniform mat4 uViewProj;
uniform vec3 uCamPos;
uniform float uViewportHeight;
uniform float uPointScale;
uniform float uPointClamp;
uniform float uAlpha;

out vec3 vColor;
out float vOpacity;
out float vSeed;

void main() {
    vec3 rel = aPos - uCamPos;
    vec4 clip = uViewProj * vec4(rel, 1.0);
    gl_Position = clip;

    float dist = max(clip.w, 1200.0);
    float ps = (aRadius * uViewportHeight * 1.15 * uPointScale) / dist;
    gl_PointSize = clamp(ps, 4.0, uPointClamp);

    // Gently fade nebulae if camera flies right through their center
    float nearFade = smoothstep(800.0, 6500.0, length(rel));
    vColor = aColor;
    vOpacity = aOpacity * uAlpha * nearFade;
    vSeed = aSeed;
}
