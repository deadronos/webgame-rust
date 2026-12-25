in vec2 vUv;
uniform sampler2D uTex;
uniform vec2 uDir;

out vec4 fragColor;

void main() {
    const float W[5] = float[5](0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    vec3 res = texture(uTex, vUv).rgb * W[0];
    for (int i = 1; i < 5; i++) {
        vec2 off = uDir * float(i) * 1.65;
        res += texture(uTex, vUv + off).rgb * W[i];
        res += texture(uTex, vUv - off).rgb * W[i];
    }
    fragColor = vec4(res, 1.0);
}
