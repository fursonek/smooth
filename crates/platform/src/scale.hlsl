// The picture of a small window, made larger.

cbuffer Where : register(b0) {
    float2 from;      // The first dot of the window in its picture, and how many there are.
    float2 size;
    float2 to;        // The same on the screen.
    float2 to_size;
    float4 pointer;   // Where the pointer goes, from -1 to 1: left, top, right, bottom.
};
Texture2D<float4> picture : register(t0);

float4 whole(uint n : SV_VertexID) : SV_Position {
    return float4(n == 1 ? 3 : -1, n == 2 ? -3 : 1, 0, 1);
}

float3 dot_at(float2 p) {
    return saturate(picture.Load(int3(from + clamp(p, 0, size - 1), 0)).rgb);
}
float light(float3 c) {
    return dot(c, float3(0.299, 0.587, 0.114));
}
// Lanczos with two lobes.
float weight(float d) {
    d = min(d, 2);
    float x = 3.14159265 * max(d, 1e-3);
    return 2 * sin(x) * sin(x / 2) / (x * x);
}

// Each dot is mixed from the sixteen around it. Along an edge the mix reaches further than across it, so that slanted lines do
// not turn into stairs.
float4 larger(float4 at : SV_Position) : SV_Target {
    float2 p = (at.xy - to) / to_size * size - 0.5;
    float2 first = floor(p), part = p - first;
    float3 c[16];
    float l[16];
    int i;
    for (i = 0; i < 16; i++) {
        c[i] = dot_at(first + float2(i % 4, i / 4) - 1);
        l[i] = light(c[i]);
    }
    // Which way it gets lighter, with the angle doubled: there and back is the same edge.
    float2 way = 0;
    float much = 0;
    for (i = 0; i < 4; i++) {
        int2 o = int2(i % 2, i / 2);
        int k = 5 + o.x + 4 * o.y;
        float2 g = float2(l[k + 1] - l[k - 1], l[k + 4] - l[k - 4]);
        float2 near = lerp(1 - part, part, (float2)o);
        way += near.x * near.y * float2(g.x * g.x - g.y * g.y, 2 * g.x * g.y);
        much += near.x * near.y * dot(g, g);
    }
    float len = length(way);
    float2 across = float2(1, 0);
    float clear = 0;
    if (len > 1e-6) {
        float half_cos = way.x / len;
        across = float2(sqrt(saturate((1 + half_cos) / 2)), (way.y < 0 ? -1 : 1) * sqrt(saturate((1 - half_cos) / 2)));
        clear = saturate(len / (much + 1e-6)) * saturate(much * 40);
    }
    float2 along = float2(-across.y, across.x);
    float3 sum = 0;
    float all = 0;
    for (i = 0; i < 16; i++) {
        float2 d = float2(i % 4, i / 4) - 1 - part;
        float w = weight(length(float2(dot(d, across), dot(d, along) * lerp(1, 0.55, clear))));
        sum += c[i] * w;
        all += w;
    }
    // Not lighter or darker than what is next to it, or edges would get a halo.
    float3 low = min(min(c[5], c[6]), min(c[9], c[10])), high = max(max(c[5], c[6]), max(c[9], c[10]));
    return float4(clamp(sum / all, low, high), 1);
}

// The larger picture once more, a little crisper.
float4 crisp(float4 at : SV_Position) : SV_Target {
    int2 p = int2(at.xy - to), last = int2(to_size) - 1;
    float3 c = picture.Load(int3(p, 0)).rgb;
    float3 a = picture.Load(int3(max(p.x - 1, 0), p.y, 0)).rgb, b = picture.Load(int3(min(p.x + 1, last.x), p.y, 0)).rgb;
    float3 d = picture.Load(int3(p.x, max(p.y - 1, 0), 0)).rgb, e = picture.Load(int3(p.x, min(p.y + 1, last.y), 0)).rgb;
    float3 low = min(c, min(min(a, b), min(d, e))), high = max(c, max(max(a, b), max(d, e)));
    return float4(clamp(c + 0.7 * (c - (a + b + d + e) / 4), low, high), 1);
}

// Every dot as it is, only larger.
float4 dots(float4 at : SV_Position) : SV_Target {
    return float4(dot_at(floor((at.xy - to) / to_size * size)), 1);
}

struct Spot {
    float4 at : SV_Position;
    float2 on : TEXCOORD0;
};
Spot corner(uint n : SV_VertexID) {
    float2 k = float2(n & 1, n >> 1);
    Spot s;
    s.at = float4(lerp(pointer.xy, pointer.zw, k), 0, 1);
    float2 all;
    picture.GetDimensions(all.x, all.y);
    s.on = k * all;
    return s;
}
float4 arrow(Spot s) : SV_Target {
    return picture.Load(int3(s.on, 0));
}
