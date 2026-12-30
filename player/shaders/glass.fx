// The body shared by Direct3D and OpenGL. Each backend adds a short prelude and its entry points.
//
// G[0]  window width and height in pixels, pixels per point, black and white (0 to 1)
// G[1]  pointer x and y in pixels, how much the light follows it, dither seed
// G[2]  share of the new backdrop, pulse of the music, unused, unused
// P[0]  centre and half size of the shape, pixels
// P[1]  kind (0 lens, 1 clear film, 2 backdrop, 3 fade), corner radius, bend, blur scale
// P[2]  tint and its strength
// P[3]  film, rim, shadow, opacity
// P[4]  glow under the pointer, magnification, unused, unused

float luma(float3 c) { return dot(c, float3(0.2627, 0.678, 0.0593)); }

float3 finish(float3 c) {
    float grey = luma(c);
    return lerp(c, float3(grey, grey, grey), G[0].w);
}

// Below one step of an 8-bit display. It hides the bands in slow gradients.
float dither(float2 at) { return (frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715)))) - 0.5) / 255.0; }

float3 backdrop(float2 at) {
    float2 uv = at / G[0].xy;
    float3 c = lerp(FROM(uv), TO(uv), G[2].x);
    // Black and white gets a deeper black.
    float grey = luma(c);
    c = lerp(c, float3(grey, grey, grey) * (0.28 + 0.95 * grey), G[0].w);
    float2 away = (uv - float2(0.5, 0.42)) * float2(1.0, 0.8);
    c *= 1.0 + G[2].y * exp(-5.0 * dot(away, away));
    float d = dither(at);
    return c + float3(d, d, d);
}

float box(float2 p, float2 b, float r) {
    float2 q = abs(p) - b + float2(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, float2(0.0, 0.0))) - r;
}

float4 effect(float2 at) {
    float kind = P[1].x;
    if (kind > 1.5) {
        float3 c = backdrop(at);
        if (kind < 2.5) return float4(c, 1.0);
        // Rows dissolve into the backdrop towards the lower edge of this shape.
        float t = smoothstep(0.0, 1.0, (at.y - P[0].y + P[0].w) / (2.0 * P[0].w)) * P[3].w;
        return float4(c * t, t);
    }
    float scale = G[0].z;
    float2 p = at - P[0].xy;
    float2 b = P[0].zw;
    float r = P[1].y;
    float sd = box(p, b, r);
    float cover = saturate(0.5 - sd) * P[3].w;
    float shade = 0.0;
    if (P[3].z > 0.0) {
        float soft = 22.0 * scale;
        float below = box(p - float2(0.0, 9.0 * scale), b - float2(soft, soft) * 0.35, r);
        float fall = 1.0 - smoothstep(-soft, soft, below);
        shade = P[3].z * fall * fall * P[3].w;
    }
    if (cover <= 0.0) return float4(0.0, 0.0, 0.0, shade);

    // Outward direction of the nearest edge.
    float2 q = abs(p) - b + float2(r, r);
    float2 side = float2(p.x < 0.0 ? -1.0 : 1.0, p.y < 0.0 ? -1.0 : 1.0);
    float2 n = side * (q.x > 0.0 && q.y > 0.0 ? q / max(length(q), 0.001) : (q.x > q.y ? float2(1.0, 0.0) : float2(0.0, 1.0)));
    float d = max(-sd, 0.0);
    float bezel = max(min(r, 24.0 * scale), 1.0);
    float slope = 1.0 - saturate(d / bezel);

    float2 toward = G[1].xy - at;
    float reach = length(toward);
    float2 fixedLight = float2(-0.49, -0.87);
    float2 light = normalize(lerp(fixedLight, toward / max(reach, 1.0), G[1].z * 0.85));
    float facing = dot(n, light);
    float halo = G[1].z * P[4].x * exp(-reach * reach / (2.0 * 120.0 * 120.0 * scale * scale));

    float3 c;
    float alpha;
    float film = P[3].x * (1.15 - 0.5 * saturate((p.y + b.y) / (2.0 * b.y)));
    if (kind < 0.5) {
        // Convex glass: near the rim light comes from further inside, colours part slightly.
        float push = P[1].z * bezel * pow(slope, 2.4);
        float2 from = at - p * P[4].y;
        c.r = SCENE((from - n * push * 1.07) / G[0].xy).r;
        c.g = SCENE((from - n * push) / G[0].xy).g;
        c.b = SCENE((from - n * push * 0.93) / G[0].xy).b;
        float grey = luma(c);
        c = lerp(float3(grey, grey, grey), c, 1.35 - 0.35 * G[0].w);
        c = lerp(c, P[2].rgb, P[2].a);
        c += float3(film, film, film) + 0.10 * P[3].y * slope * slope * (0.35 + 0.65 * abs(facing));
        alpha = 1.0;
    } else {
        // A film of light over whatever is already there.
        alpha = saturate(film + P[2].a);
        c = lerp(float3(1.0, 1.0, 1.0), P[2].rgb, P[2].a / max(alpha, 0.001));
    }
    float line_ = saturate(1.0 - abs(d - 0.55 * scale) / (0.85 * scale));
    float lit = 0.20 + 0.80 * pow(saturate(facing), 1.7) + 0.42 * pow(saturate(-facing), 2.4);
    float shine = saturate(P[3].y * line_ * lit + halo);
    // Light on top of premultiplied colour.
    float3 rgb = c * alpha;
    rgb = rgb + (float3(1.0, 1.0, 1.0) - rgb) * shine;
    alpha = alpha + (1.0 - alpha) * shine;
    rgb = finish(rgb) + dither(at) * alpha;
    return float4(rgb * cover, alpha * cover + shade * (1.0 - alpha * cover));
}

// Blur by halving and doubling the picture. P[0].xy is half a pixel of the source, P[0].z is 0 on the way down and 1 on the way up.
float4 blur(float2 uv) {
    float2 h = P[0].xy;
    if (P[0].z < 0.5) {
        float4 sum = IMAGE(uv) * 4.0;
        sum += IMAGE(uv + float2(-h.x, -h.y)) + IMAGE(uv + float2(h.x, -h.y)) + IMAGE(uv + float2(-h.x, h.y)) + IMAGE(uv + float2(h.x, h.y));
        return sum / 8.0;
    }
    float4 sum = IMAGE(uv + float2(-2.0 * h.x, 0.0)) + IMAGE(uv + float2(2.0 * h.x, 0.0)) + IMAGE(uv + float2(0.0, -2.0 * h.y)) + IMAGE(uv + float2(0.0, 2.0 * h.y));
    sum += (IMAGE(uv + float2(-h.x, -h.y)) + IMAGE(uv + float2(h.x, -h.y)) + IMAGE(uv + float2(-h.x, h.y)) + IMAGE(uv + float2(h.x, h.y))) * 2.0;
    return sum / 12.0;
}
