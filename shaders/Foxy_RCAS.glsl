// Foxy Player - nitidez RCAS, el filtro de nitidez de AMD FidelityFX Super Resolution 1.0.
// Algoritmo publicado por AMD en ffx_fsr1.h (licencia MIT).
// __ATT__ lo reemplaza el programa: atenuación en pasos (0 = máxima nitidez, 2 = mínima).

//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Foxy RCAS (nitidez estilo FSR)

#define FSR_RCAS_LIMIT (0.25 - (1.0 / 16.0))
#define FOXY_ATT __ATT__

vec4 hook() {
    // Cruz de 5 muestras: arriba (b), izquierda (d), centro (e), derecha (f), abajo (h)
    vec3 b = HOOKED_texOff(vec2( 0.0, -1.0)).rgb;
    vec3 d = HOOKED_texOff(vec2(-1.0,  0.0)).rgb;
    vec4 e4 = HOOKED_tex(HOOKED_pos);
    vec3 e = e4.rgb;
    vec3 f = HOOKED_texOff(vec2( 1.0,  0.0)).rgb;
    vec3 h = HOOKED_texOff(vec2( 0.0,  1.0)).rgb;

    // Mínimo y máximo del anillo de vecinos
    vec3 mn4 = min(min(b, d), min(f, h));
    vec3 mx4 = max(max(b, d), max(f, h));

    // Límites del lóbulo para cada canal (con un mínimo para no dividir entre cero)
    vec3 hitMin = min(mn4, e) / max(4.0 * mx4, vec3(1e-5));
    vec3 hitMax = (1.0 - max(mx4, e)) / min(4.0 * mn4 - 4.0, vec3(-1e-5));
    vec3 lobeRGB = max(-hitMin, hitMax);
    float lobe = max(-FSR_RCAS_LIMIT, min(max(max(lobeRGB.r, lobeRGB.g), lobeRGB.b), 0.0)) * exp2(-FOXY_ATT);

    float rcpL = 1.0 / (4.0 * lobe + 1.0);
    vec3 col = (lobe * (b + d + f + h) + e) * rcpL;
    return vec4(col, e4.a);
}
