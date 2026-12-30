// Faces and edges of bodies in world coordinates, seen through a camera that is given as one
// matrix and three direction vectors. The lighting is the CPU renderer's, so the two pictures
// can be compared. A second set of entry points writes which face or edge is at each pixel.

struct Frame {
    view_proj: mat4x4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    fwd: vec4<f32>,
    // xyz: the eye; w: 1 for a perspective view
    eye: vec4<f32>,
    // the section's planes, xyz: normal; w: offset. What lies where dot(p, n) > w is cut away
    // (by any plane, or with cut.y == 1 only by all of them).
    planes: array<vec4<f32>, 4>,
    // x: planes in use, y: 1 when every plane must take a point, z: caps (0 open, 1 filled,
    // 2 hatched), w: the first body + 1 that only dresses the view (0 none)
    cut: vec4<u32>,
    // rgb: the colour of the caps; w: 1 for each body's own colour, darker
    cap: vec4<f32>,
    // x: x-ray opacity (0 off), y: opacity of hidden edges, z: dash cell in pixels,
    // w: hatch spacing in mm
    look: vec4<f32>,
    // bodies (number + 1) the cut leaves whole
    uncut: array<vec4<u32>, 8>,
    // x: section on, y: number of marks, z: the target is sRGB, w: wire mode (0 shaded,
    // 1 shaded with the triangle edges over it, 2 wire only: dark faces)
    flags: vec4<u32>,
    // x: body + 1, y: 0 whole body, 1 face, 2 edge; z: index or all ones for any; w: 1 hover, 2 selected
    marks: array<vec4<u32>, 64>,
    // the theme's colours: 0 edge, 1 selected, 2 hover, 3 wire (rgb); 4 the ground at the top,
    // 5 the ground at the bottom (rgb; w of 4 is 1 when the ground is drawn as a gradient)
    colours: array<vec4<f32>, 6>,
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
    // the box round the body, a little larger
    lo: vec4<f32>,
    hi: vec4<f32>,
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

fn body_is_cut() -> bool {
    let id = body.ids.x;
    // the bodies that dress the view (numbered from cut.w - 1 on) are never cut
    if frame.cut.w != 0u && id > frame.cut.w - 1u {
        return false;
    }
    for (var i = 0u; i < 8u; i++) {
        let u = frame.uncut[i];
        if u.x == id || u.y == id || u.z == id || u.w == id {
            return false;
        }
    }
    return true;
}

fn removed(world: vec3<f32>) -> bool {
    if frame.flags.x != 1u || !body_is_cut() {
        return false;
    }
    var any = false;
    var all = true;
    for (var i = 0u; i < frame.cut.x; i++) {
        let p = frame.planes[i];
        let out = dot(world, p.xyz) > p.w;
        any = any || out;
        all = all && out;
    }
    if frame.cut.y == 1u {
        return all;
    }
    return any;
}

fn cut(world: vec3<f32>) {
    if removed(world) {
        discard;
    }
}

// Where the ray through a point of the inside of a body (seen through the cut) meets the cut:
// the plane where the ray comes into what is kept. xyz: the point; w: the plane, or -1.
fn cap_point(world: vec3<f32>) -> vec4<f32> {
    var o = world;
    var r = frame.fwd.xyz;
    var t_world = 0.0;
    if frame.eye.w > 0.5 {
        o = frame.eye.xyz;
        r = normalize(world - frame.eye.xyz);
        t_world = length(world - frame.eye.xyz);
    }
    let all = frame.cut.y == 1u;
    var best_t = -1e30;
    if all {
        best_t = 1e30;
    }
    var best = -1;
    for (var i = 0u; i < frame.cut.x; i++) {
        let p = frame.planes[i];
        let dn = dot(p.xyz, r);
        // only a plane the ray crosses from the side taken away to the kept side
        if dn >= -1e-6 {
            continue;
        }
        let t = (p.w - dot(p.xyz, o)) / dn;
        if (all && t < best_t) || (!all && t > best_t) {
            best_t = t;
            best = i32(i);
        }
    }
    if best < 0 || best_t > t_world + 1e-3 {
        return vec4<f32>(world, -1.0);
    }
    return vec4<f32>(o + r * best_t, f32(best));
}

fn cap_colour(at: vec4<f32>) -> vec3<f32> {
    var c = frame.cap.rgb;
    if frame.cap.w > 0.5 {
        c = body.colour.rgb * 0.72;
    }
    if frame.cut.z == 2u {
        let n = frame.planes[u32(at.w)].xyz;
        var a = vec3<f32>(1.0, 0.0, 0.0);
        if abs(n.x) > 0.9 {
            a = vec3<f32>(0.0, 1.0, 0.0);
        }
        let u = normalize(cross(n, a));
        let v = cross(n, u);
        let s = (dot(at.xyz, u) + dot(at.xyz, v)) / (frame.look.w * 1.41421356);
        if fract(s) < 0.18 {
            c = mix(c, frame.colours[0].rgb, 0.85);
        }
    }
    return c;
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

struct GroundOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) down: f32,
}

// One triangle over the whole picture, at the far plane, before the bodies.
@vertex
fn ground_vs(@builtin(vertex_index) i: u32) -> GroundOut {
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var o: GroundOut;
    o.clip = vec4<f32>(p[i], 1.0, 1.0);
    o.down = (1.0 - p[i].y) * 0.5;
    return o;
}

@fragment
fn ground_fs(i: GroundOut) -> @location(0) vec4<f32> {
    let c = mix(frame.colours[4].xyz, frame.colours[5].xyz, clamp(i.down, 0.0, 1.0));
    return output(c, 1.0);
}

struct FaceIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) face: u32,
}

struct FaceOut {
    // the same depth in every pass, so that the caps meet the faces exactly
    @builtin(position) @invariant clip: vec4<f32>,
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
    return shade(i, texel);
}

// The caps: drawn after the faces and edges, over the inside of a body seen through the cut
// (a face seen from behind), where that inside is what is in front (the same depth as the
// face pass gave it, so nothing kept that lies in front is painted over, and the edges round
// the inside are). Everything else is left as it is.
@fragment
fn face_cap_fs(i: FaceOut) -> @location(0) vec4<f32> {
    // which way the triangle faces: its own flat normal (from the derivatives, worked out before
    // anything is discarded), turned outwards as the corners' normals say
    var flat_n = cross(dpdx(i.world), dpdy(i.world));
    if dot(flat_n, i.normal) < 0.0 {
        flat_n = -flat_n;
    }
    cut(i.world);
    var ray = frame.fwd.xyz;
    if frame.eye.w > 0.5 {
        ray = i.world - frame.eye.xyz;
    }
    if dot(flat_n, ray) <= 0.0 || frame.cut.z == 0u || !body_is_cut() {
        discard;
    }
    // (a plane past the body does not cap it: the inside seen at the rim of what is kept is not
    // seen through the cut)
    let at = cap_point(i.world);
    if at.w < 0.0 || any(at.xyz < body.lo.xyz) || any(at.xyz > body.hi.xyz) {
        discard;
    }
    return output(cap_colour(at), 1.0);
}

// Faces that are not seen but hide what is behind them (the colour is not written).
@fragment
fn face_hide_fs(i: FaceOut) -> @location(0) vec4<f32> {
    cut(i.world);
    return vec4<f32>(0.0);
}

fn shade(i: FaceOut, texel: vec4<f32>) -> vec4<f32> {
    var alpha = body.colour.a;
    if frame.look.x > 0.0 {
        alpha = min(alpha, frame.look.x);
    }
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
        base = mix(base, frame.colours[1].rgb, 0.7);
    } else if mark == 1u {
        base = mix(base, frame.colours[2].rgb, 0.5);
    }
    if frame.flags.w == 2u {
        // wire only: the faces are dark and still hide what lies behind them, so that the wire
        // drawn over them reads (a selection still shows)
        var dark = mix(vec3<f32>(0.07, 0.08, 0.10), body.colour.rgb, 0.1);
        if mark == 2u {
            dark = mix(dark, frame.colours[1].rgb, 0.5);
        } else if mark == 1u {
            dark = mix(dark, frame.colours[2].rgb, 0.35);
        }
        return output(dark, alpha);
    }
    var spec = vec3<f32>(0.0);
    if body.shade.x > 0.0 {
        // the highlight of a light that shines along the key direction, seen along the view
        let h = normalize(key - f);
        let sharp = 8.0 + 120.0 * body.shade.x;
        spec = mix(vec3<f32>(1.0), base, body.shade.y)
            * (body.shade.x * pow(max(dot(n, h), 0.0), sharp));
    }
    return output(base * k + spec, alpha);
}

@fragment
fn face_id_fs(i: FaceOut) -> @location(0) vec4<u32> {
    cut(i.world);
    return vec4<u32>(body.ids.x, (KIND_FACE << 30u) | i.face, 0u, 0u);
}

struct EdgeIn {
    @location(0) position: vec3<f32>,
    @location(1) edge: u32,
    @location(2) along: f32,
}

struct EdgeOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) edge: u32,
    @location(2) along: f32,
}

@vertex
fn edge_vs(v: EdgeIn) -> EdgeOut {
    var o: EdgeOut;
    o.clip = frame.view_proj * vec4<f32>(v.position, 1.0);
    o.world = v.position;
    o.edge = v.edge;
    o.along = v.along;
    return o;
}

@fragment
fn edge_fs(i: EdgeOut) -> @location(0) vec4<f32> {
    cut(i.world);
    var c = frame.colours[0].rgb;
    let mark = mark_of(KIND_EDGE, i.edge);
    if mark == 2u {
        // a selected edge: the selection colour a little deeper, so it reads on a selected face
        c = frame.colours[1].rgb * vec3<f32>(1.0, 0.45 / 0.55, 0.0);
    } else if mark == 1u {
        c = frame.colours[2].rgb * vec3<f32>(0.0, 0.6 / 0.7, 1.0);
    }
    return output(c, 1.0);
}

// An edge behind the faces: dashed and faint. The dashes follow the edge, a dash and a gap of
// look.z pixels each (`style::dash_on`); the pixels along come from the millimetres along and
// how many of them one pixel spans here.
@fragment
fn edge_hidden_fs(i: EdgeOut) -> @location(0) vec4<f32> {
    let per_pixel = max(fwidth(i.along), 1e-6);
    cut(i.world);
    if fract(i.along / (per_pixel * 2.0 * frame.look.z)) >= 0.5 {
        discard;
    }
    return output(frame.colours[0].rgb, frame.look.y);
}

// The outline of a body: the edge colour, darker.
@fragment
fn outline_fs(i: EdgeOut) -> @location(0) vec4<f32> {
    cut(i.world);
    return output(frame.colours[0].rgb * 0.6, 1.0);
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
        return output(frame.colours[3].rgb, 1.0);
    }
    // over the shaded surface: dark on a light body, light on a dark one
    let lum = dot(body.colour.rgb, vec3<f32>(0.3, 0.59, 0.11));
    var c = vec3<f32>(0.04, 0.06, 0.12);
    if lum < 0.3 {
        c = vec3<f32>(0.85, 0.9, 1.0);
    }
    return output(c, 1.0);
}
