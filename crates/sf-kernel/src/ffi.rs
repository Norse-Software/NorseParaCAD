//! The raw bridge to the C++ shim. Nothing outside this crate sees it.
//!
//! This is the only place the `unsafe` the bridge macro generates is allowed.
//! Everything public is a safe wrapper in `shape.rs` and `modeling.rs`.
#![allow(unsafe_code)]
#![allow(clippy::too_many_arguments)]

#[cxx::bridge(namespace = "sf")]
pub mod raw {
    /// A point or vector.
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Vec3 {
        x: f64,
        y: f64,
        z: f64,
    }

    /// Polylines, one after another: `counts[i]` points of `dim` numbers each, taken in turn
    /// from `coords`; `kinds[i]` says what sort of line it is.
    #[derive(Debug, Clone, PartialEq, Default)]
    struct Lines {
        kinds: Vec<u8>,
        counts: Vec<u32>,
        coords: Vec<f64>,
    }

    /// Where an edge is entered and which way it points there.
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct EdgeStart {
        found: bool,
        point: Vec3,
        tangent: Vec3,
    }

    /// Bounding box. `empty` when the shape has no extent.
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct BBox {
        empty: bool,
        min: Vec3,
        max: Vec3,
    }

    /// Size and counts, measured as the old kernel measured them.
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Props {
        volume: f64,
        area: f64,
        centre: Vec3,
        bbox: BBox,
        faces: usize,
        edges: usize,
        vertices: usize,
        solids: usize,
    }

    /// The triangles of one face, in world coordinates, wound outwards.
    #[derive(Debug, Clone, PartialEq, Default)]
    struct FaceMesh {
        /// False when the face has no mesh (it will not triangulate, or was not meshed).
        meshed: bool,
        /// How far the mesh strays from the surface, as the mesher reports it.
        deflection: f64,
        /// x, y, z for each node.
        positions: Vec<f64>,
        /// A unit normal for each node, same layout.
        normals: Vec<f64>,
        /// Three node numbers per triangle.
        indices: Vec<u32>,
    }

    /// A point that may not have been found.
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Found {
        found: bool,
        point: Vec3,
    }

    /// What an edge is, for flattening it onto a plane.
    #[derive(Debug, Clone, PartialEq, Default)]
    struct FacePlane {
        found: bool,
        origin: Vec3,
        normal: Vec3,
        xdir: Vec3,
    }

    /// The surface of a face, in the terms of its kind (see `surface_type`): a plane
    /// has an origin, a normal (`axis`) and an X direction; a cylinder an axis through
    /// `origin` and `r1` for the radius; a cone `r1` the radius at the origin and `r2`
    /// the half angle; a sphere `r1`; a torus `r1` the major and `r2` the minor radius.
    struct SurfaceInfo {
        kind: i32,
        origin: Vec3,
        axis: Vec3,
        xdir: Vec3,
        r1: f64,
        r2: f64,
    }

    struct EdgeInfo {
        /// 0 a straight line, 1 a circle or arc, 2 anything else.
        kind: i32,
        first: Vec3,
        last: Vec3,
        centre: Vec3,
        axis: Vec3,
        radius: f64,
        first_parameter: f64,
        last_parameter: f64,
        /// Points along a curve that is not a line (x, y, z each), when it can be sampled.
        samples: Vec<f64>,
    }

    /// One product of a STEP file: a part (it has a shape) or an assembly.
    #[derive(Debug, Clone, PartialEq, Default)]
    struct StepProduct {
        key: i64,
        name: String,
        is_assembly: bool,
        /// `#rrggbb`, or empty.
        colour: String,
    }

    /// One placement of a product inside an assembly.
    #[derive(Debug, Clone, PartialEq, Default)]
    struct StepChild {
        parent: usize,
        product: usize,
        name: String,
        /// The 3 x 3 part of the transformation as OpenCASCADE reports it
        /// (scale included), row by row.
        matrix: [f64; 9],
        translation: [f64; 3],
        scale: f64,
        negative: bool,
    }

    unsafe extern "C++" {
        include!("sf-kernel/cpp/shim.h");

        type Shape;
        type ShapeList;
        type StepModel;
        type StepOut;

        fn init(parallel_booleans: bool, parallel_mesh: bool, verbose: bool);

        fn shape_null() -> UniquePtr<Shape>;
        fn clone_shape(a: &Shape) -> UniquePtr<Shape>;
        fn is_null(a: &Shape) -> bool;
        fn same_shape(a: &Shape, b: &Shape) -> bool;
        fn shape_type(a: &Shape) -> i32;

        fn list_new() -> UniquePtr<ShapeList>;
        fn list_push(list: Pin<&mut ShapeList>, s: &Shape);
        fn list_len(list: &ShapeList) -> usize;
        fn list_get(list: &ShapeList, i: usize) -> Result<UniquePtr<Shape>>;

        fn make_box(
            dx: f64,
            dy: f64,
            dz: f64,
            ox: f64,
            oy: f64,
            oz: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn make_cylinder(
            r: f64,
            h: f64,
            ox: f64,
            oy: f64,
            oz: f64,
            ax: f64,
            ay: f64,
            az: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn make_cone(
            r1: f64,
            r2: f64,
            h: f64,
            ox: f64,
            oy: f64,
            oz: f64,
            ax: f64,
            ay: f64,
            az: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn make_sphere(r: f64, ox: f64, oy: f64, oz: f64) -> Result<UniquePtr<Shape>>;
        fn make_torus(
            r1: f64,
            r2: f64,
            ox: f64,
            oy: f64,
            oz: f64,
            ax: f64,
            ay: f64,
            az: f64,
        ) -> Result<UniquePtr<Shape>>;

        fn polygon_face(xyz: &[f64]) -> Result<UniquePtr<Shape>>;
        fn polygon_face_with_holes(xyz: &[f64], counts: &[u32]) -> Result<UniquePtr<Shape>>;
        fn circle_face(
            cx: f64,
            cy: f64,
            cz: f64,
            nx: f64,
            ny: f64,
            nz: f64,
            r: f64,
        ) -> Result<UniquePtr<Shape>>;

        fn polyline_wire(xyz: &[f64], closed: bool) -> Result<UniquePtr<Shape>>;
        fn circle_wire(
            cx: f64,
            cy: f64,
            cz: f64,
            nx: f64,
            ny: f64,
            nz: f64,
            r: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn line_edge(
            x0: f64,
            y0: f64,
            z0: f64,
            x1: f64,
            y1: f64,
            z1: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn arc_edge(three_points: &[f64]) -> Result<UniquePtr<Shape>>;
        fn vertex_at(x: f64, y: f64, z: f64) -> Result<UniquePtr<Shape>>;
        fn wire_of(edges: &ShapeList) -> Result<UniquePtr<Shape>>;
        fn circle_edge(
            cx: f64,
            cy: f64,
            cz: f64,
            nx: f64,
            ny: f64,
            nz: f64,
            xx: f64,
            xy: f64,
            xz: f64,
            r: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn arc_edge_angles(
            cx: f64,
            cy: f64,
            cz: f64,
            nx: f64,
            ny: f64,
            nz: f64,
            xx: f64,
            xy: f64,
            xz: f64,
            r: f64,
            a0: f64,
            a1: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn ellipse_edge(
            cx: f64,
            cy: f64,
            cz: f64,
            nx: f64,
            ny: f64,
            nz: f64,
            xx: f64,
            xy: f64,
            xz: f64,
            major: f64,
            minor: f64,
            a0: f64,
            a1: f64,
            full: bool,
        ) -> Result<UniquePtr<Shape>>;
        fn spline_edge(xyz: &[f64]) -> Result<UniquePtr<Shape>>;
        fn rational_bezier_edge(xyz: &[f64], weights: &[f64]) -> Result<UniquePtr<Shape>>;
        fn planar_face(
            ox: f64,
            oy: f64,
            oz: f64,
            nx: f64,
            ny: f64,
            nz: f64,
            outline: &Shape,
            holes: &ShapeList,
        ) -> Result<UniquePtr<Shape>>;
        fn split_face(host: &Shape, tools: &ShapeList) -> Result<UniquePtr<Shape>>;
        fn face_contains(face: &Shape, x: f64, y: f64, z: f64) -> Result<bool>;
        fn face_interior_point(face: &Shape) -> Result<Found>;
        fn face_plane(face: &Shape) -> Result<FacePlane>;
        fn curve_type(edge: &Shape) -> Result<i32>;
        fn surface_info(face: &Shape) -> Result<SurfaceInfo>;
        fn edge_faces(shape: &Shape) -> Result<Vec<i32>>;
        fn shape_distance(a: &Shape, b: &Shape) -> Result<f64>;
        fn half_space(face: &Shape, x: f64, y: f64, z: f64) -> Result<UniquePtr<Shape>>;
        fn first_hit(
            tool: &Shape,
            face: &Shape,
            profile: &Shape,
            reach: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn distance_to_point(shape: &Shape, x: f64, y: f64, z: f64) -> Result<f64>;
        fn surface_type(face: &Shape) -> Result<i32>;
        fn is_reversed(a: &Shape) -> bool;
        fn edge_info(edge: &Shape, deflection: f64, refine: bool) -> Result<EdgeInfo>;

        fn translate(a: &Shape, dx: f64, dy: f64, dz: f64) -> Result<UniquePtr<Shape>>;
        fn place_frame(
            a: &Shape,
            ox: f64,
            oy: f64,
            oz: f64,
            zx: f64,
            zy: f64,
            zz: f64,
            xx: f64,
            xy: f64,
            xz: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn sweep_pipe(profile_wire: &Shape, path_wire: &Shape) -> Result<UniquePtr<Shape>>;
        fn helix_wire(radius: f64, pitch: f64, height: f64) -> Result<UniquePtr<Shape>>;
        fn thread_ridge(
            r_in: f64,
            r_out: f64,
            w_in: f64,
            w_out: f64,
            pitch: f64,
            length: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn thread_ridge_tapered(
            r_in: f64,
            r_out: f64,
            w_in: f64,
            w_out: f64,
            pitch: f64,
            length: f64,
            taper: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn coil_solid(
            kind: i32,
            a: f64,
            b: f64,
            radius: f64,
            pitch: f64,
            turns: f64,
            left: bool,
            flat_ends: bool,
        ) -> Result<UniquePtr<Shape>>;
        fn rotate(
            a: &Shape,
            ox: f64,
            oy: f64,
            oz: f64,
            ax: f64,
            ay: f64,
            az: f64,
            radians: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn scale(a: &Shape, factor: f64, ax: f64, ay: f64, az: f64) -> Result<UniquePtr<Shape>>;
        fn mirror(
            a: &Shape,
            ox: f64,
            oy: f64,
            oz: f64,
            nx: f64,
            ny: f64,
            nz: f64,
            xx: f64,
            xy: f64,
            xz: f64,
        ) -> Result<UniquePtr<Shape>>;

        fn to_xy(
            a: &Shape,
            ox: f64,
            oy: f64,
            oz: f64,
            nx: f64,
            ny: f64,
            nz: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn outer_wire(face: &Shape) -> Result<UniquePtr<Shape>>;
        #[allow(clippy::too_many_arguments)]
        fn hlr_project(
            shape: &Shape,
            out: Vec3,
            xdir: Vec3,
            hidden: bool,
            tangents: bool,
            refine: bool,
        ) -> Result<Lines>;
        fn wire_points(face: &Shape, refine: bool) -> Result<Lines>;
        fn behind_plane(
            shape: &Shape,
            point: Vec3,
            normal: Vec3,
            reach: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn shared_area(a: &Shape, b: &Shape) -> Result<f64>;
        fn offset_wire(wire: &Shape, value: f64) -> Result<UniquePtr<Shape>>;
        fn wire_edges(wire: &Shape) -> UniquePtr<ShapeList>;
        fn edge_start(edge: &Shape) -> Result<EdgeStart>;
        fn face_of_wire(wire: &Shape) -> Result<UniquePtr<Shape>>;
        fn extrude(profile: &Shape, vx: f64, vy: f64, vz: f64) -> Result<UniquePtr<Shape>>;
        fn revolve(
            profile: &Shape,
            ox: f64,
            oy: f64,
            oz: f64,
            ax: f64,
            ay: f64,
            az: f64,
            radians: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn extrude_tapered(
            profile: &Shape,
            vx: f64,
            vy: f64,
            vz: f64,
            taper_radians: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn sweep(profile: &Shape, path: &Shape) -> Result<UniquePtr<Shape>>;
        fn loft(profiles: &ShapeList, solid: bool, ruled: bool) -> Result<UniquePtr<Shape>>;
        fn boolean_op(base: &Shape, tool: &Shape, op: i32) -> Result<UniquePtr<Shape>>;
        fn fuse_all(shapes: &ShapeList) -> Result<UniquePtr<Shape>>;
        fn unify(a: &Shape) -> UniquePtr<Shape>;
        fn heal(a: &Shape) -> UniquePtr<Shape>;
        fn check(a: &Shape, what: &str) -> Result<UniquePtr<Shape>>;
        /// The volume alone (much less work than `measure`).
        fn solid_volume(a: &Shape) -> Result<f64>;
        fn is_valid_shape(a: &Shape) -> bool;
        fn fillet(a: &Shape, edges: &[i32], radius: f64) -> Result<UniquePtr<Shape>>;
        fn chamfer(a: &Shape, edges: &[i32], dist: f64) -> Result<UniquePtr<Shape>>;
        fn shell(a: &Shape, faces: &[i32], thickness: f64) -> Result<UniquePtr<Shape>>;
        /// The whole body offset as a solid (negative: inwards), some faces by their own amount.
        fn offset_solid(
            a: &Shape,
            offset: f64,
            special: &[i32],
            special_offsets: &[f64],
        ) -> Result<UniquePtr<Shape>>;
        fn shell_signed(
            a: &Shape,
            faces: &[i32],
            offset: f64,
            special: &[i32],
            special_offsets: &[f64],
        ) -> Result<UniquePtr<Shape>>;
        fn chamfer_by(
            body: &Shape,
            edges: &[i32],
            mode: i32,
            a: f64,
            b: f64,
            flip: bool,
        ) -> Result<UniquePtr<Shape>>;
        fn fillet_variable(
            body: &Shape,
            edges: &[i32],
            r1: f64,
            r2: f64,
        ) -> Result<UniquePtr<Shape>>;
        #[allow(clippy::too_many_arguments)]
        fn draft_faces(
            body: &Shape,
            faces: &[i32],
            px: f64,
            py: f64,
            pz: f64,
            angle: f64,
            ox: f64,
            oy: f64,
            oz: f64,
            nx: f64,
            ny: f64,
            nz: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn face_outward_normal(face: &Shape) -> Result<Vec3>;
        fn compound_of(shapes: &ShapeList) -> UniquePtr<Shape>;

        fn count_sub(a: &Shape, kind: i32) -> usize;
        fn sub_shape(a: &Shape, kind: i32, index: usize) -> Result<UniquePtr<Shape>>;
        fn pieces(a: &Shape) -> UniquePtr<ShapeList>;

        fn measure(a: &Shape) -> Result<Props>;
        /// Ten numbers per solid: volume, centre, then Ixx Iyy Izz Ixy Ixz Iyz about it.
        fn solid_moments(a: &Shape) -> Result<Vec<f64>>;
        fn bounding_box(a: &Shape) -> Result<BBox>;
        fn face_area(a: &Shape) -> Result<f64>;
        fn edge_length(a: &Shape) -> Result<f64>;
        fn shape_centre(a: &Shape) -> Result<Vec3>;

        fn mesh_deflection(a: &Shape) -> f64;
        fn mesh_shape(a: &Shape, tolerance: f64) -> Result<bool>;
        fn face_mesh(a: &Shape, index: usize) -> Result<FaceMesh>;
        fn edge_polyline(a: &Shape, index: usize, deflection: f64) -> Result<Vec<f64>>;

        fn read_step(path: &str) -> Result<UniquePtr<Shape>>;
        fn read_iges(path: &str) -> Result<UniquePtr<Shape>>;
        fn read_brep_file(path: &str) -> Result<UniquePtr<Shape>>;
        fn write_step(a: &Shape, path: &str) -> Result<()>;
        fn write_iges(a: &Shape, path: &str) -> Result<()>;
        fn write_stl(
            a: &Shape,
            path: &str,
            deflection: f64,
            angular: f64,
            ascii: bool,
        ) -> Result<()>;
        fn write_brep_file(a: &Shape, path: &str) -> Result<()>;

        fn read_step_model(path: &str) -> Result<UniquePtr<StepModel>>;
        fn model_product_count(m: &StepModel) -> usize;
        fn model_product(m: &StepModel, index: usize) -> StepProduct;
        fn model_child_count(m: &StepModel) -> usize;
        fn model_child(m: &StepModel, index: usize) -> StepChild;
        fn model_roots(m: &StepModel) -> Vec<usize>;
        fn model_shape(m: &StepModel, product: usize) -> Result<UniquePtr<Shape>>;
        fn transformed_copy(
            a: &Shape,
            matrix: &[f64],
            translation: &[f64],
        ) -> Result<UniquePtr<Shape>>;

        fn step_out_new() -> Result<UniquePtr<StepOut>>;
        fn step_out_part(
            out: Pin<&mut StepOut>,
            shape: &Shape,
            name: &str,
            colour: &str,
        ) -> Result<usize>;
        fn step_out_assembly(out: Pin<&mut StepOut>, name: &str) -> Result<usize>;
        fn step_out_component(
            out: Pin<&mut StepOut>,
            assembly: usize,
            product: usize,
            matrix: &[f64],
            translation: &[f64],
            name: &str,
        ) -> Result<()>;
        fn step_out_write(out: &StepOut, path: &str, inch: bool) -> Result<()>;

        fn write_brep(a: &Shape) -> Result<String>;
        fn read_brep(text: &str) -> Result<UniquePtr<Shape>>;

        fn face_uv_bounds(face: &Shape) -> Result<Vec<f64>>;
        fn face_eval(face: &Shape, u: f64, v: f64) -> Result<Vec<f64>>;
        fn face_project(face: &Shape, x: f64, y: f64, z: f64) -> Result<Vec<f64>>;
        fn face_eval_many(face: &Shape, uv: &[f64]) -> Result<Vec<f64>>;
        fn face_project_many(face: &Shape, xyz: &[f64]) -> Result<Vec<f64>>;
        fn face_contains_many(face: &Shape, xyz: &[f64]) -> Result<Vec<u8>>;
        fn face_inside_uv_many(face: &Shape, uv: &[f64]) -> Result<Vec<u8>>;
        fn face_uv_nodes(a: &Shape, index: usize) -> Result<Vec<f64>>;
        fn face_uv_triangles(a: &Shape, index: usize) -> Result<Vec<u32>>;

        // surfaces (F13.6, cpp/surface.cpp)
        fn free_edge_count(a: &Shape) -> usize;
        fn sew_faces(a: &Shape, tolerance: f64) -> Result<UniquePtr<Shape>>;
        fn solid_from_shell(a: &Shape) -> Result<UniquePtr<Shape>>;
        fn fill_edges(edges: &Shape) -> Result<UniquePtr<Shape>>;
        fn extend_faces(a: &Shape, length: f64) -> Result<UniquePtr<Shape>>;
        fn thicken_surface(a: &Shape, offset: f64) -> Result<UniquePtr<Shape>>;
        fn pipe_surface(profile: &Shape, path: &Shape) -> Result<UniquePtr<Shape>>;
        fn trim_surface(
            surface: &Shape,
            tool: &Shape,
            keep_inside: bool,
        ) -> Result<UniquePtr<Shape>>;

        // face functions and non-uniform scale (cpp/faces.cpp)
        fn delete_faces(body: &Shape, faces: &[i32]) -> Result<UniquePtr<Shape>>;
        fn face_lineage(
            before: &Shape,
            made: &[i64],
            changed: &[i64],
            after: &Shape,
            id: i64,
        ) -> Result<Vec<i64>>;
        fn offset_faces(body: &Shape, faces: &[i32], by: &[f64]) -> Result<UniquePtr<Shape>>;
        fn replace_face_by(body: &Shape, face: i32, target: &Shape) -> Result<UniquePtr<Shape>>;
        fn face_section(face: &Shape, tool: &Shape) -> Result<UniquePtr<Shape>>;
        // a flat face rolled onto a cylinder (cpp/wrap.cpp)
        fn wrap_on_cylinder(
            face: &Shape,
            frame: &[f64],
            radius: f64,
            reverse: bool,
        ) -> Result<UniquePtr<Shape>>;
        fn bend_body(
            body: &Shape,
            frame: &[f64],
            radius: f64,
            angle: f64,
        ) -> Result<UniquePtr<Shape>>;
        // sweeps and lofts with more control (cpp/sweeps.cpp)
        fn edge_point_at(edge: &Shape, fraction: f64) -> Result<EdgeStart>;
        fn loft_ex(
            profiles: &ShapeList,
            solid: bool,
            ruled: bool,
            closed: bool,
            continuity: i32,
            smoothing: bool,
        ) -> Result<UniquePtr<Shape>>;
        fn rail_sweep(
            profiles: &ShapeList,
            rail1: &Shape,
            rail2: &Shape,
            solid: bool,
        ) -> Result<UniquePtr<Shape>>;
        /// The worst place where a sweep would fold through itself: `x` the reach of the
        /// profile towards the inside of the bend, `y` the bend's radius (0: no such place).
        fn sweep_fold(profile: &Shape, path: &Shape, twist: f64) -> Result<Vec3>;
        fn guided_sweep(
            profile: &Shape,
            path: &Shape,
            guide: &Shape,
            mode: i32,
            twist: f64,
        ) -> Result<UniquePtr<Shape>>;
        fn scale_axes(
            a: &Shape,
            sx: f64,
            sy: f64,
            sz: f64,
            ox: f64,
            oy: f64,
            oz: f64,
        ) -> Result<UniquePtr<Shape>>;
    }
}

pub use raw::*;
