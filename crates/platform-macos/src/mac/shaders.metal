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
    float opacidad;
};

vertex VSalida vs_capa(uint vid [[vertex_id]], constant Capa& c [[buffer(0)]]) {
    float2 e = float2(float(vid & 1), float(vid >> 1));
    float2 p = c.rect.xy + e * c.rect.zw;
    VSalida o;
    o.pos = float4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
    o.uv = c.uv.xy + e * c.uv.zw;
    o.opacidad = c.opacidad;
    return o;
}

// Texturas con alfa premultiplicado (capturas opacas, imágenes y texto de CoreGraphics).
fragment float4 fs_capa(VSalida in [[stage_in]],
                        texture2d<float> t [[texture(0)]],
                        sampler s [[sampler(0)]]) {
    return t.sample(s, in.uv) * in.opacidad;
}

vertex VSalida vs_completo(uint vid [[vertex_id]]) {
    float2 e = float2(float(vid & 1), float(vid >> 1));
    VSalida o;
    o.pos = float4(e.x * 2.0 - 1.0, 1.0 - e.y * 2.0, 0.0, 1.0);
    o.uv = e;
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
                            constant Yuv& p [[buffer(0)]]) {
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
    return float4(saturate(rgb), 1.0) * in.opacidad;
}
