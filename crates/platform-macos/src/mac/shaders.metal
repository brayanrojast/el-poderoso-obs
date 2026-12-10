#include <metal_stdlib>
using namespace metal;

struct Capa {
    float4 rect;     // x, y, w, h en el lienzo (0..1, y hacia abajo)
    float4 uv;       // u, v, du, dv de la textura
    float opacidad;
};

struct VSalida {
    float4 pos [[position]];
    float2 uv;
    float2 local; // 0..1 dentro de la capa
    float opacidad;
};

vertex VSalida vs_capa(uint vid [[vertex_id]], constant Capa& c [[buffer(0)]]) {
    float2 e = float2(float(vid & 1), float(vid >> 1));
    float2 p = c.rect.xy + e * c.rect.zw;
    VSalida o;
    o.pos = float4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
    o.uv = c.uv.xy + e * c.uv.zw;
    o.local = e;
    o.opacidad = c.opacidad;
    return o;
}

// Quitar un color (pantalla verde): se compara en el plano de color (Cb, Cr), sin la luz.
struct Croma {
    float4 color;     // rgb del color a quitar; w = 1 si el filtro está activo
    float similitud;
    float suavidad;
    float premultiplicar;
    float _r1;
    float4 borde; // rgb del borde; w = grosor en píxeles
    float4 forma; // radio de las esquinas, ancho y alto de la capa en píxeles; w = 1 si hay forma o borde
};

// Esquinas redondeadas, círculo y borde (distancia con signo a un rectángulo redondeado).
float4 aplicar_forma(float4 c, float2 e, constant Croma& k) {
    if (k.forma.w < 0.5) {
        return c;
    }
    float2 tam = max(k.forma.yz, float2(1.0));
    float2 m = tam * 0.5;
    float r = min(k.forma.x, min(m.x, m.y));
    float2 q = abs((e - 0.5) * tam) - m + r;
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
    float cubre = saturate(0.5 - d);
    if (k.borde.w > 0.0) {
        float b = saturate(d + k.borde.w + 0.5);
        c = mix(c, float4(k.borde.rgb, 1.0), b);
    }
    return c * cubre;
}

float2 cbcr(float3 c) {
    float y = dot(c, float3(0.2126, 0.7152, 0.0722));
    return float2((c.b - y) / 1.8556, (c.r - y) / 1.5748);
}

// Devuelve el color premultiplicado con el alfa del croma aplicado.
float4 aplicar_croma(float4 c, constant Croma& k) {
    if (k.color.w < 0.5) {
        return c;
    }
    float3 rgb = c.a > 0.0 ? c.rgb / c.a : c.rgb;
    float d = distance(cbcr(rgb), cbcr(k.color.rgb)) * 2.0;
    float a = smoothstep(k.similitud, k.similitud + max(k.suavidad, 0.001), d);
    // Quitar el reflejo verde de los bordes.
    float y = dot(rgb, float3(0.2126, 0.7152, 0.0722));
    rgb = mix(float3(y), rgb, a);
    return float4(rgb * a * c.a, a * c.a);
}

// Texturas con alfa premultiplicado (capturas opacas, imágenes y texto de CoreGraphics).
fragment float4 fs_capa(VSalida in [[stage_in]],
                        texture2d<float> t [[texture(0)]],
                        sampler s [[sampler(0)]],
                        constant Croma& k [[buffer(1)]]) {
    float4 c = t.sample(s, in.uv);
    if (k.premultiplicar > 0.5) {
        c.rgb *= c.a;
    }
    return aplicar_forma(aplicar_croma(c, k), in.local, k) * in.opacidad;
}

vertex VSalida vs_completo(uint vid [[vertex_id]]) {
    float2 e = float2(float(vid & 1), float(vid >> 1));
    VSalida o;
    o.pos = float4(e.x * 2.0 - 1.0, 1.0 - e.y * 2.0, 0.0, 1.0);
    o.uv = e;
    o.local = e;
    o.opacidad = 1.0;
    return o;
}

// BT.709, rango completo.
constant float3 K709 = float3(0.2126, 0.7152, 0.0722);

fragment float fs_luma(VSalida in [[stage_in]],
                       texture2d<float> t [[texture(0)]],
                       sampler s [[sampler(0)]]) {
    float3 rgb = t.sample(s, in.uv).rgb;
    return dot(rgb, K709);
}

// Destino a media resolución: el muestreo bilineal en el centro de cada bloque 2×2 promedia los 4 píxeles.
fragment float2 fs_croma(VSalida in [[stage_in]],
                         texture2d<float> t [[texture(0)]],
                         sampler s [[sampler(0)]]) {
    float3 rgb = t.sample(s, in.uv).rgb;
    float y = dot(rgb, K709);
    float cb = (rgb.b - y) / 1.8556 + 0.5;
    float cr = (rgb.r - y) / 1.5748 + 0.5;
    return float2(cb, cr);
}

struct Yuv {
    float rango_completo; // 1 = '420f', 0 = '420v' (16..235)
    float bt709;          // 1 = BT.709 (HD), 0 = BT.601
};

// Cámara en su formato nativo (NV12): la conversión a RGB se hace aquí, en la GPU.
fragment float4 fs_capa_yuv(VSalida in [[stage_in]],
                            texture2d<float> ty [[texture(0)]],
                            texture2d<float> tc [[texture(1)]],
                            sampler s [[sampler(0)]],
                            constant Yuv& p [[buffer(0)]],
                            constant Croma& k [[buffer(1)]]) {
    float y = ty.sample(s, in.uv).r;
    float2 c = tc.sample(s, in.uv).rg - 0.5;
    if (p.rango_completo < 0.5) {
        y = (y - 16.0 / 255.0) * (255.0 / 219.0);
        c = c * (255.0 / 224.0);
    }
    float3 rgb;
    if (p.bt709 > 0.5) {
        rgb = float3(y + 1.5748 * c.y, y - 0.1873 * c.x - 0.4681 * c.y, y + 1.8556 * c.x);
    } else {
        rgb = float3(y + 1.402 * c.y, y - 0.344136 * c.x - 0.714136 * c.y, y + 1.772 * c.x);
    }
    return aplicar_forma(aplicar_croma(float4(saturate(rgb), 1.0), k), in.local, k) * in.opacidad;
}
