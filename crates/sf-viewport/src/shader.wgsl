// Faces and edges of bodies in world coordinates, seen through a camera that is given as one
// matrix and three direction vectors. The lighting is the CPU renderer's, so the two pictures
// can be compared. A second set of entry points writes which face or edge is at each pixel.

struct Frame {
    view_proj: mat4x4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    fwd: vec4<f32>,
    // xyz: normal; w: offset. What lies where dot(p, n) > w is cut away.
    section: vec4<f32>,
    // x: section on, y: number of marks, z: the target is sRGB, w: wire mode (0 shaded,
    // 1 shaded with the triangle edges over it, 2 wire only: dark faces)
    flags: vec4<u32>,
    // x: body + 1, y: 0 whole body, 1 face, 2 edge; z: index or all ones for any; w: 1 hover, 2 selected
    marks: array<vec4<u32>, 64>,
}

struct BodyData {
    // rgb: the colour (a tint when there is a texture); a: opacity
    colour: vec4<f32>,
    // x: body + 1, y: projection (0 planar, 1 box, 2 cylindrical)
    ids: vec4<u32>,
    // x: tile size in mm, y: rotation in radians, zw: offset in mm
    place: vec4<f32>,
    // x: gloss, y: metallic, z: 1 when there is a texture
    shade: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var<uniform> body: BodyData;
@group(1) @binding(1) var tile: texture_2d<f32>;
@group(1) @binding(2) var tile_sampler: sampler;

const ALL: u32 = 0xffffffffu;
const KIND_FACE: u32 = 1u;
const KIND_EDGE: u32 = 2u;

fn mark_of(kind: u32, index: u32) -> u32 {
    var best = 0u;
    for (var i = 0u; i < frame.flags.y; i++) {
        let m = frame.marks[i];
        if m.x == body.ids.x && (m.y == 0u || (m.y == kind && (m.z == ALL || m.z == index))) {
            best = max(best, m.w);
        }
    }
    return best;
}

fn cut(world: vec3<f32>) {
    if frame.flags.x == 1u && dot(world, frame.section.xyz) > frame.section.w {
        discard;
    }
}

fn output(c: vec3<f32>, alpha: f32) -> vec4<f32> {
    let v = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    if frame.flags.z == 1u {
        return vec4<f32>(pow(v, vec3<f32>(2.2)), alpha);
    }
    return vec4<f32>(v, alpha);
}

// Where a point of the world is on the tile: millimetres of the projection, moved, turned and
// divided by the tile size.
fn tile_coord(world: vec3<f32>, normal: vec3<f32>) -> vec2<f32> {
    let a = abs(normal);
    var uv = world.xy;
    if body.ids.y == 1u {
        if a.z >= a.x && a.z >= a.y {
            uv = world.xy;
        } else if a.x >= a.y {
            uv = world.yz;
        } else {
            uv = world.xz;
        }
    } else if body.ids.y == 2u {
        if a.z < max(a.x, a.y) {
            uv = vec2<f32>(atan2(world.y, world.x) * length(world.xy), world.z);
        }
    }
    let rel = uv - body.place.zw;
    let c = cos(body.place.y);
    let s = sin(body.place.y);
    return vec2<f32>(c * rel.x + s * rel.y, c * rel.y - s * rel.x) / body.place.x;
}

struct FaceIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) face: u32,
}

struct FaceOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) face: u32,
}

@vertex
fn face_vs(v: FaceIn) -> FaceOut {
    var o: FaceOut;
    o.clip = frame.view_proj * vec4<f32>(v.position, 1.0);
    o.world = v.position;
    o.normal = v.normal;
    o.face = v.face;
    return o;
}

@fragment
fn face_fs(i: FaceOut) -> @location(0) vec4<f32> {
    // sampled before anything is discarded, so that the sampling is in uniform flow
    let texel = textureSample(tile, tile_sampler, tile_coord(i.world, i.normal));
    cut(i.world);
    let f = frame.fwd.xyz;
    let u = frame.up.xyz;
    let r = frame.right.xyz;
    let key = normalize(f * -0.8 + u * 0.5 + r * -0.3);
    let fill = normalize(f * -0.6 + u * -0.3 + r * 0.7);
    var n = normalize(i.normal);
    if dot(n, f) > 0.0 {
        n = -n;
    }
    let k = min(0.28 + 0.62 * max(dot(n, key), 0.0) + 0.25 * max(dot(n, fill), 0.0), 1.0);
    var base = body.colour.rgb;
    if body.shade.z > 0.5 {
        base = base * texel.rgb;
    }
    let mark = mark_of(KIND_FACE, i.face);
    if mark == 2u {
        base = mix(base, vec3<f32>(1.0, 0.55, 0.1), 0.7);
    } else if mark == 1u {
        base = mix(base, vec3<f32>(0.3, 0.7, 1.0), 0.5);
    }
    if frame.flags.w == 2u {
        // wire only: the faces are dark and still hide what lies behind them, so that the wire
        // drawn over them reads (a selection still shows)
        var dark = mix(vec3<f32>(0.07, 0.08, 0.10), body.colour.rgb, 0.1);
        if mark == 2u {
            dark = mix(dark, vec3<f32>(1.0, 0.55, 0.1), 0.5);
        } else if mark == 1u {
            dark = mix(dark, vec3<f32>(0.3, 0.7, 1.0), 0.35);
        }
        return output(dark, body.colour.a);
    }
    var spec = vec3<f32>(0.0);
    if body.shade.x > 0.0 {
        // the highlight of a light that shines along the key direction, seen along the view
        let h = normalize(key - f);
        let sharp = 8.0 + 120.0 * body.shade.x;
        spec = mix(vec3<f32>(1.0), base, body.shade.y)
            * (body.shade.x * pow(max(dot(n, h), 0.0), sharp));
    }
    return output(base * k + spec, body.colour.a);
}

@fragment
fn face_id_fs(i: FaceOut) -> @location(0) vec4<u32> {
    cut(i.world);
    return vec4<u32>(body.ids.x, (KIND_FACE << 30u) | i.face, 0u, 0u);
}

struct EdgeIn {
    @location(0) position: vec3<f32>,
    @location(1) edge: u32,
}

struct EdgeOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) edge: u32,
}

@vertex
fn edge_vs(v: EdgeIn) -> EdgeOut {
    var o: EdgeOut;
    o.clip = frame.view_proj * vec4<f32>(v.position, 1.0);
    o.world = v.position;
    o.edge = v.edge;
    return o;
}

@fragment
fn edge_fs(i: EdgeOut) -> @location(0) vec4<f32> {
    cut(i.world);
    var c = vec3<f32>(0.12, 0.2, 0.55);
    let mark = mark_of(KIND_EDGE, i.edge);
    if mark == 2u {
        c = vec3<f32>(1.0, 0.45, 0.0);
    } else if mark == 1u {
        c = vec3<f32>(0.0, 0.6, 1.0);
    }
    return output(c, 1.0);
}

@fragment
fn edge_id_fs(i: EdgeOut) -> @location(0) vec4<u32> {
    cut(i.world);
    return vec4<u32>(body.ids.x, (KIND_EDGE << 30u) | i.edge, 0u, 0u);
}

// The triangle edges of the faces (a line list over the face vertices).
struct WireOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
}

@vertex
fn wire_vs(v: FaceIn) -> WireOut {
    var o: WireOut;
    o.clip = frame.view_proj * vec4<f32>(v.position, 1.0);
    o.world = v.position;
    return o;
}

@fragment
fn wire_fs(i: WireOut) -> @location(0) vec4<f32> {
    cut(i.world);
    if frame.flags.w == 2u {
        return output(vec3<f32>(0.62, 0.82, 1.0), 1.0);
    }
    // over the shaded surface: dark on a light body, light on a dark one
    let lum = dot(body.colour.rgb, vec3<f32>(0.3, 0.59, 0.11));
    var c = vec3<f32>(0.04, 0.06, 0.12);
    if lum < 0.3 {
        c = vec3<f32>(0.85, 0.9, 1.0);
    }
    return output(c, 1.0);
}
