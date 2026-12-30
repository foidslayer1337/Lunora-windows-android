cbuffer Rows : register(b0) { float4 R[8]; };
Texture2D t_first : register(t0);
Texture2D t_scene : register(t1);
Texture2D t_from : register(t2);
Texture2D t_to : register(t3);
SamplerState smooth_ : register(s0);
#define G(i) R[i]
#define P(i) R[3 + i]
#define IMAGE(uv) t_first.SampleLevel(smooth_, uv, 0)
#define SCENE(uv) t_scene.SampleLevel(smooth_, uv, 0)
#define FROM(uv) t_from.SampleLevel(smooth_, uv, 0).rgb
#define TO(uv) t_to.SampleLevel(smooth_, uv, 0).rgb

struct Corner {
    float4 at : SV_Position;
    float2 uv : TEXCOORD;
    float4 colour : COLOR;
};

BODY

Corner mesh_vertex(float2 position : POSITION, float2 uv : TEXCOORD, float4 colour : COLOR) {
    float2 at = position * R[0].z / R[0].xy;
    Corner o = { float4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), uv, colour };
    return o;
}

float4 mesh_pixel(Corner i) : SV_Target {
    float4 c = IMAGE(i.uv) * i.colour;
    return float4(finish(c.rgb), c.a);
}

Corner effect_vertex(uint n : SV_VertexID) {
    float2 corner = float2(n == 1 || n > 2 && n != 4 ? 1.0 : -1.0, n == 2 || n > 3 ? 1.0 : -1.0);
    float margin = R[6].z > 0.0 && R[4].x < 1.5 ? 40.0 * R[0].z : 1.0;
    float2 at = (R[3].xy + corner * (R[3].zw + margin)) / R[0].xy;
    Corner o = { float4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), float2(0.0, 0.0), float4(0.0, 0.0, 0.0, 0.0) };
    return o;
}

float4 effect_pixel(Corner i) : SV_Target { return effect(i.at.xy); }

Corner blur_vertex(uint n : SV_VertexID) {
    float2 uv = float2(n == 1 ? 2.0 : 0.0, n == 2 ? 2.0 : 0.0);
    Corner o = { float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv, float4(0.0, 0.0, 0.0, 0.0) };
    return o;
}

float4 blur_pixel(Corner i) : SV_Target { return blur(i.uv); }
