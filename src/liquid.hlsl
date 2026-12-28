// Liquid glass, for liquid.rs. After a change run shaders.ps1: the bytecode beside this file is what's built in.
// The shapes are those of shadow.rs (`Outline`), by the same distances, so glass, shadow and window agree.

struct Form
{
    float4 turn; // from the window's pixels to the shape's own canvas: turned and flipped
    float4 at;   // where that begins on the window; its middle; half its width
    float4 size; // how far down it goes, its corners' radius, its shoulders', and its top (if it has one)
    float4 how;  // the sheet's height if it stands on its bottom (or -1), 1 if it ends where it hangs from, 1 if it has a top, its corners' power
};

cbuffer Frame : register(b0)
{
    float4 Back;  // where the window begins on the picture of what's behind, px; one pixel of that picture
    float4 Lens;  // how wide the bent rim is, px; how far it bends; how far colours part; how near shapes melt together
    float4 Tone;  // how much black there is over it; how strong colours are; how frosted its middle is; grain
    float4 Light; // where light comes from (x, y); how strong it is at the edge; how wide that line is, px
    float4 Hues[3]; // colours that drift through it; the first one's a: how much of them there is
    float4 More;  // seconds, for the drift; how many shapes; 1: soft at the edges by itself; how strongly bright things are held back
    Form Forms[4];
};

cbuffer Blur : register(b1)
{
    float4 Step;     // one step, in parts of the picture; how many there are to each side
    float4 Taps[16]; // how far away, how much it counts
};

Texture2D Sharp : register(t0);
Texture2D Soft : register(t1);
Texture2D Frosted : register(t2);
SamplerState Smooth : register(s0);

static const float3 EYE = float3(0.21, 0.72, 0.07);

float4 corner(uint i : SV_VertexID) : SV_Position
{
    return float4(i == 1 ? 3 : -1, i == 2 ? -3 : 1, 0, 1);
}

// ---- What's behind it, blurred: a quarter as large first, which can't be told from full size

float4 quarter(float4 pos : SV_Position) : SV_Target
{
    float2 uv = pos.xy * Step.xy;
    float2 by = Step.xy * 0.25;
    return 0.25 * (Sharp.SampleLevel(Smooth, uv - by, 0) + Sharp.SampleLevel(Smooth, uv + by, 0)
        + Sharp.SampleLevel(Smooth, uv + float2(by.x, -by.y), 0) + Sharp.SampleLevel(Smooth, uv + float2(-by.x, by.y), 0));
}

float4 blur(float4 pos : SV_Position) : SV_Target
{
    // Step.w holds the size across the other way: both passes are as large.
    float2 one = Taps[15].xy;
    float2 uv = pos.xy * one;
    float4 all = Sharp.SampleLevel(Smooth, uv, 0) * Taps[0].y;
    [loop] for (int i = 1; i < (int)Step.z; i++)
    {
        float2 by = Step.xy * Taps[i].x;
        all += (Sharp.SampleLevel(Smooth, uv + by, 0) + Sharp.SampleLevel(Smooth, uv - by, 0)) * Taps[i].y;
    }
    return all;
}

// ---- The shapes

// How far from a shape's edge (less than 0 is inside), and which way is out. That comes along with the distance:
// looking at four more places around each pixel would be five times the work.
float3 far(Form f, float2 p)
{
    float2 by = p - f.at.xy;
    float2 q = float2(dot(by, f.turn.xy), dot(by, f.turn.zw));
    float up = f.how.x >= 0 ? -1 : 1;
    if (up < 0) q.y = f.how.x - q.y;
    float side = q.x < f.at.z ? -1 : 1, ax = abs(q.x - f.at.z), r = f.size.y, mid = (f.size.w + f.size.x) * 0.5;
    float down = f.how.z > 0 && q.y < mid ? -1 : 1;
    float2 c = float2(ax - (f.at.w - r), f.how.z > 0 ? abs(q.y - mid) - ((f.size.x - f.size.w) * 0.5 - r) : q.y - (f.size.x - r));
    float2 o = max(c, 0);
    float3 all;
    [branch] if (max(c.x, c.y) > 0)
    {
        // A circle, or a softer curve (`Corner` in shadow.rs): its own measure, made even by how fast it grows.
        float l = length(o);
        all = float3(l - r, o / max(l, 1e-4));
        if (f.how.w > 2 && min(o.x, o.y) > 0)
        {
            float2 g = pow(o, f.how.w - 1);
            float sum = dot(g, o), reach = pow(sum, 1 / f.how.w), fast = max(length(g), 1e-6);
            all = float3((reach - r) * sum / (reach * fast), g / fast);
        }
    }
    else
    {
        // Where two sides are as far away, their lines are rounded off, or a crease would show.
        float k = max(r, 6), h = max(k - abs(c.x - c.y), 0) / k;
        float2 g = c.x > c.y ? float2(1 - h * 0.5, h * 0.5) : float2(h * 0.5, 1 - h * 0.5);
        all = float3(min(max(c.x, c.y) + h * h * k * 0.25, 0) - r, normalize(g));
    }
    all.z *= down;
    // Its shoulders: a quarter round that isn't there, and the tip beyond it.
    float2 e = float2(ax - f.at.w, q.y) - f.size.z;
    if (f.size.z > 0 && e.y <= 0)
    {
        float2 to = e.x <= 0 ? e : e + float2(0, f.size.z);
        float l = max(length(to), 1e-4), d = e.x <= 0 ? f.size.z - l : l;
        if (d < all.x) all = float3(d, e.x <= 0 ? -to / l : to / l);
    }
    if (f.how.y > 0 && -q.y > all.x) all = float3(-q.y, 0, -1);
    all.y *= side;
    all.z *= up;
    return float3(all.x, all.y * f.turn.xy + all.z * f.turn.zw);
}

// All of them. Those that are near each other run together like drops.
float3 field(float2 p)
{
    float3 all = far(Forms[0], p);
    [loop] for (int i = 1; i < (int)More.y; i++)
    {
        float3 one = far(Forms[i], p);
        float k = max(Lens.w, 0.01), h = max(k - abs(all.x - one.x), 0) / k, w = all.x < one.x ? h * 0.5 : 1 - h * 0.5;
        all = float3(min(all.x, one.x) - h * h * k * 0.25, lerp(all.yz, one.yz, w));
    }
    return all;
}

float3 behind(float2 p, float frost)
{
    float2 uv = (p + Back.xy) * Back.zw;
    float3 soft = Soft.SampleLevel(Smooth, uv, 0).rgb;
    return frost < 0.5
        ? lerp(Sharp.SampleLevel(Smooth, uv, 0).rgb, soft, frost * 2)
        : lerp(soft, Frosted.SampleLevel(Smooth, uv, 0).rgb, frost * 2 - 1);
}

float hash(float2 p)
{
    float3 q = frac(p.xyx * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return frac((q.x + q.y) * q.z);
}

float4 glass(float4 pos : SV_Position) : SV_Target
{
    float2 p = pos.xy;
    float3 f = field(p);
    float d = f.x;
    float whole = More.z > 0 ? saturate(0.5 - d) : 1;
    if (whole <= 0) return 0;

    float t = saturate(1 + d / Lens.x); // 0 where it's flat, 1 at its edge
    float2 out_ = t > 0 ? f.yz : 0;
    // Round at its edge, like a lens: the further out, the steeper, and the further in is what shows there.
    float bent = 0.45 * t * t + 0.55 * (1 - sqrt(saturate(1 - t * t)));
    float2 by = -out_ * Lens.y * bent;
    float frost = Tone.z * (1 - 0.9 * smoothstep(0.05, 0.8, t));
    float3 c = behind(p + by, frost);
    [branch] if (Lens.z > 0 && t > 0.05)
    {
        c.r = behind(p + by * (1 - Lens.z), frost).r;
        c.b = behind(p + by * (1 + Lens.z), frost).b;
    }

    // Bright things are held back, so white words can be read over them; then colours are made stronger.
    c = lerp(c, c / (1 + c), More.w);
    c = saturate(dot(c, EYE) + (c - dot(c, EYE)) * Tone.y);
    c *= 1 - Tone.x * (1 - 0.3 * t * t);
    // No lighter than white words can be read on (4.5 to 1), however clear it's set; at the rim there are none.
    float bright = dot(c, EYE), top = lerp(0.44, 0.85, smoothstep(0.3, 1, t));
    c *= min(1, (top * 0.7 + 0.3 * top * (1 - exp(-max(bright - top * 0.7, 0) / (top * 0.3)))) / max(bright, 1e-3) + step(bright, top * 0.7));

    [branch] if (Hues[0].a > 0)
    {
        // Three colours that wander slowly and run into each other.
        float2 q = (p + Back.xy) * 0.0031;
        float s = More.x;
        float a = 0.5 + 0.5 * sin(q.x * 2.1 + s * 0.21 + 1.7 * sin(q.y * 1.7 - s * 0.13));
        float b = 0.5 + 0.5 * sin(q.y * 2.6 - s * 0.17 + 1.3 * sin(q.x * 1.3 + s * 0.11) + 2.0);
        float3 hue = lerp(lerp(Hues[0].rgb, Hues[1].rgb, a), Hues[2].rgb, b * 0.6);
        c = lerp(c, sqrt(hue * hue * 0.8 + c * c * 0.2), Hues[0].a);
    }

    [branch] if (Light.z > 0 && t > 0)
    {
        // A fine line where the edge faces the light, a fainter one across from it, and a soft sheen inside.
        float to = dot(out_, Light.xy);
        float lit = saturate(to), back = saturate(-to);
        float k = lit * lit + 0.45 * back * back;
        float w = max(Light.w, 0.5), line_ = (d + w) / w;
        line_ = exp(-line_ * line_ * 1.6);
        float3 near = Frosted.SampleLevel(Smooth, (p + out_ * Lens.x + Back.xy) * Back.zw, 0).rgb;
        float3 ray = lerp(1, near / max(dot(near, EYE), 0.15), 0.35);
        float t4 = t * t * t * t;
        c *= 1 - 0.22 * t * t * (1 - k) * Light.z;
        c += ray * Light.z * (line_ * (0.10 + 0.62 * k) + t4 * 0.12 * k);
    }

    c = saturate(c) + (hash(floor(p)) - 0.5) * Tone.w / 255;
    return float4(saturate(c) * whole, whole);
}

// ---- Is it another picture?

cbuffer Judge : register(b2)
{
    int4 Part; // which part of them counts, px
}

// Two pictures, a square of 8 x 8 pixels at a time: something is drawn only where they differ (liquid.rs asks whether anything was).
float4 other(float4 pos : SV_Position) : SV_Target
{
    int2 from = Part.xy + int2(pos.xy) * 8, to = min(from + 8, Part.zw);
    float most = 0;
    [loop] for (int y = from.y; y < to.y; y++)
        [loop] for (int x = from.x; x < to.x; x++) {
            float3 by = abs(Sharp.Load(int3(x, y, 0)).rgb - Soft.Load(int3(x, y, 0)).rgb);
            most = max(most, max(by.r, max(by.g, by.b)));
        }
    clip(most - 0.5 / 255.0);
    return 1;
}
