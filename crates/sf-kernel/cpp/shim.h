// C++ side of the OpenCASCADE bridge.
//
// The logic here follows the old Python kernel module step by step (same
// algorithm settings, same fallbacks, same messages), because the Rust side is
// measured against it. Errors are thrown as std::runtime_error with the message
// the user will see; the bridge turns them into Rust errors.
#pragma once

#include <cstdint>
#include <map>
#include <memory>
#include <string>
#include <vector>

#include "rust/cxx.h"
#include <TopAbs_ShapeEnum.hxx>
#include <TopExp.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TopoDS_Shape.hxx>

namespace sf {

// Shared structs, defined by the bridge.
struct Props;
struct BBox;
struct Vec3;
struct Found;
struct EdgeInfo;
struct SurfaceInfo;
struct FacePlane;
struct EdgeStart;
struct Lines;
struct FaceMesh;
struct StepProduct;
struct StepChild;

// One OpenCASCADE shape (a cheap, reference-counted handle).
class Shape {
 public:
  TopoDS_Shape s;
  Shape() = default;
  explicit Shape(const TopoDS_Shape& x) : s(x) {}

  // All sub-shapes of one kind, each once, in first-met order. Made the first time they are asked
  // for and kept: asking for face number i of a body with n faces one at a time would otherwise walk
  // the whole body each time (n squared, which took minutes at fifteen thousand faces). The shape
  // is never changed after it is made, so the lists stay true.
  const TopTools_IndexedMapOfShape& explored(TopAbs_ShapeEnum kind) const {
    auto it = cache_.find(kind);
    if (it == cache_.end()) {
      TopTools_IndexedMapOfShape found;
      TopExp::MapShapes(s, kind, found);
      it = cache_.emplace(kind, std::move(found)).first;
    }
    return it->second;
  }

 private:
  mutable std::map<int, TopTools_IndexedMapOfShape> cache_;
};

// An ordered list of shapes, for operations that take several.
class ShapeList {
 public:
  std::vector<TopoDS_Shape> v;
};

void init(bool parallel_booleans, bool parallel_mesh, bool verbose);

std::unique_ptr<Shape> shape_null();
std::unique_ptr<Shape> clone_shape(const Shape& a);
bool is_null(const Shape& a);
bool same_shape(const Shape& a, const Shape& b);
std::int32_t shape_type(const Shape& a);

std::unique_ptr<ShapeList> list_new();
void list_push(ShapeList& list, const Shape& s);
std::size_t list_len(const ShapeList& list);
std::unique_ptr<Shape> list_get(const ShapeList& list, std::size_t i);

// primitives
std::unique_ptr<Shape> make_box(double dx, double dy, double dz, double ox, double oy, double oz);
std::unique_ptr<Shape> make_cylinder(double r, double h, double ox, double oy, double oz,
                                     double ax, double ay, double az);
std::unique_ptr<Shape> make_cone(double r1, double r2, double h, double ox, double oy, double oz,
                                 double ax, double ay, double az);
std::unique_ptr<Shape> make_sphere(double r, double ox, double oy, double oz);
std::unique_ptr<Shape> make_torus(double r1, double r2, double ox, double oy, double oz,
                                  double ax, double ay, double az);

// profiles
std::unique_ptr<Shape> polygon_face(rust::Slice<const double> xyz);
std::unique_ptr<Shape> polygon_face_with_holes(rust::Slice<const double> xyz,
                                               rust::Slice<const std::uint32_t> counts);
std::unique_ptr<Shape> circle_face(double cx, double cy, double cz, double nx, double ny,
                                   double nz, double r);

// wires, for paths and profiles
std::unique_ptr<Shape> polyline_wire(rust::Slice<const double> xyz, bool closed);
std::unique_ptr<Shape> circle_wire(double cx, double cy, double cz, double nx, double ny,
                                   double nz, double r);
std::unique_ptr<Shape> line_edge(double x0, double y0, double z0, double x1, double y1, double z1);
std::unique_ptr<Shape> arc_edge(rust::Slice<const double> three_points);
std::unique_ptr<Shape> vertex_at(double x, double y, double z);
std::unique_ptr<Shape> wire_of(const ShapeList& edges);
std::unique_ptr<Shape> circle_edge(double cx, double cy, double cz, double nx, double ny, double nz,
                                   double xx, double xy, double xz, double r);
std::unique_ptr<Shape> arc_edge_angles(double cx, double cy, double cz, double nx, double ny,
                                       double nz, double xx, double xy, double xz, double r,
                                       double a0, double a1);
std::unique_ptr<Shape> ellipse_edge(double cx, double cy, double cz, double nx, double ny, double nz,
                                    double xx, double xy, double xz, double major, double minor,
                                    double a0, double a1, bool full);
std::unique_ptr<Shape> spline_edge(rust::Slice<const double> xyz);
std::unique_ptr<Shape> rational_bezier_edge(rust::Slice<const double> xyz, rust::Slice<const double> weights);
std::unique_ptr<Shape> planar_face(double ox, double oy, double oz, double nx, double ny, double nz,
                                   const Shape& outline, const ShapeList& holes);
std::unique_ptr<Shape> split_face(const Shape& host, const ShapeList& tools);
bool face_contains(const Shape& face, double x, double y, double z);
Found face_interior_point(const Shape& face);
FacePlane face_plane(const Shape& face);
std::int32_t curve_type(const Shape& edge);
SurfaceInfo surface_info(const Shape& face);
rust::Vec<std::int32_t> edge_faces(const Shape& shape);
double shape_distance(const Shape& a, const Shape& b);
std::unique_ptr<Shape> half_space(const Shape& face, double x, double y, double z);
std::unique_ptr<Shape> first_hit(const Shape& tool, const Shape& face, const Shape& profile,
                                 double reach);
double distance_to_point(const Shape& shape, double x, double y, double z);
std::int32_t surface_type(const Shape& face);
bool is_reversed(const Shape& a);
EdgeInfo edge_info(const Shape& edge, double deflection, bool refine);

// transforms
std::unique_ptr<Shape> translate(const Shape& a, double dx, double dy, double dz);
std::unique_ptr<Shape> place_frame(const Shape& a, double ox, double oy, double oz, double zx,
                                   double zy, double zz, double xx, double xy, double xz);
std::unique_ptr<Shape> sweep_pipe(const Shape& profile_wire, const Shape& path_wire);
std::unique_ptr<Shape> helix_wire(double radius, double pitch, double height);
std::unique_ptr<Shape> thread_ridge(double r_in, double r_out, double w_in, double w_out, double pitch,
                                    double length);
// threads on a cone (threads.cpp)
std::unique_ptr<Shape> thread_ridge_tapered(double r_in, double r_out, double w_in, double w_out,
                                            double pitch, double length, double taper);
std::unique_ptr<Shape> coil_solid(std::int32_t kind, double a, double b, double radius,
                                  double pitch, double turns, bool left, bool flat_ends);
std::unique_ptr<Shape> rotate(const Shape& a, double ox, double oy, double oz, double ax,
                              double ay, double az, double radians);
std::unique_ptr<Shape> scale(const Shape& a, double factor, double ax, double ay, double az);
std::unique_ptr<Shape> mirror(const Shape& a, double ox, double oy, double oz, double nx,
                              double ny, double nz, double xx, double xy, double xz);

// modelling
std::unique_ptr<Shape> to_xy(const Shape& a, double ox, double oy, double oz, double nx, double ny,
                             double nz);
std::unique_ptr<Shape> outer_wire(const Shape& face);
Lines hlr_project(const Shape& shape, Vec3 out, Vec3 xdir, bool hidden, bool tangents, bool refine);
Lines wire_points(const Shape& face, bool refine);
std::unique_ptr<Shape> behind_plane(const Shape& shape, Vec3 point, Vec3 normal, double reach);
double shared_area(const Shape& a, const Shape& b);
std::unique_ptr<Shape> offset_wire(const Shape& wire, double value);
std::unique_ptr<ShapeList> wire_edges(const Shape& wire);
EdgeStart edge_start(const Shape& edge);
std::unique_ptr<Shape> face_of_wire(const Shape& wire);
std::unique_ptr<Shape> extrude(const Shape& profile, double vx, double vy, double vz);
std::unique_ptr<Shape> revolve(const Shape& profile, double ox, double oy, double oz, double ax,
                               double ay, double az, double radians);
std::unique_ptr<Shape> extrude_tapered(const Shape& profile, double vx, double vy, double vz,
                                       double taper_radians);
std::unique_ptr<Shape> sweep(const Shape& profile, const Shape& path);
std::unique_ptr<Shape> loft(const ShapeList& profiles, bool solid, bool ruled);
std::unique_ptr<Shape> boolean_op(const Shape& base, const Shape& tool, std::int32_t op);
std::unique_ptr<Shape> fuse_all(const ShapeList& shapes);
std::unique_ptr<Shape> unify(const Shape& a);
std::unique_ptr<Shape> heal(const Shape& a);
std::unique_ptr<Shape> check(const Shape& a, rust::Str what);
double solid_volume(const Shape& a);
bool is_valid_shape(const Shape& a);
std::unique_ptr<Shape> fillet(const Shape& a, rust::Slice<const std::int32_t> edges, double radius);
std::unique_ptr<Shape> chamfer(const Shape& a, rust::Slice<const std::int32_t> edges, double dist);
std::unique_ptr<Shape> shell(const Shape& a, rust::Slice<const std::int32_t> faces, double thickness);
std::unique_ptr<Shape> offset_solid(const Shape& a, double offset,
                                    rust::Slice<const std::int32_t> special,
                                    rust::Slice<const double> special_offsets);
std::unique_ptr<Shape> shell_signed(const Shape& a, rust::Slice<const std::int32_t> faces,
                                    double offset, rust::Slice<const std::int32_t> special,
                                    rust::Slice<const double> special_offsets);
std::unique_ptr<Shape> chamfer_by(const Shape& body, rust::Slice<const std::int32_t> edges,
                                  std::int32_t mode, double a, double b, bool flip);
std::unique_ptr<Shape> fillet_variable(const Shape& body, rust::Slice<const std::int32_t> edges,
                                       double r1, double r2);
std::unique_ptr<Shape> draft_faces(const Shape& body, rust::Slice<const std::int32_t> faces,
                                   double px, double py, double pz, double angle, double ox,
                                   double oy, double oz, double nx, double ny, double nz);
Vec3 face_outward_normal(const Shape& face);
std::unique_ptr<Shape> compound_of(const ShapeList& shapes);

// topology
std::size_t count_sub(const Shape& a, std::int32_t kind);
std::unique_ptr<Shape> sub_shape(const Shape& a, std::int32_t kind, std::size_t index);
std::unique_ptr<ShapeList> pieces(const Shape& a);

// measurement
Props measure(const Shape& a);
// ten numbers per solid: volume, centre, inertia about it (massprops.cpp)
rust::Vec<double> solid_moments(const Shape& a);
BBox bounding_box(const Shape& a);
double face_area(const Shape& a);
double edge_length(const Shape& a);
Vec3 shape_centre(const Shape& a);

// meshing
double mesh_deflection(const Shape& a);
bool mesh_shape(const Shape& a, double tolerance);
FaceMesh face_mesh(const Shape& a, std::size_t index);
rust::Vec<double> edge_polyline(const Shape& a, std::size_t index, double deflection);

// files
std::unique_ptr<Shape> read_step(rust::Str path);
std::unique_ptr<Shape> read_iges(rust::Str path);
std::unique_ptr<Shape> read_brep_file(rust::Str path);
void write_step(const Shape& a, rust::Str path);
void write_iges(const Shape& a, rust::Str path);
void write_stl(const Shape& a, rust::Str path, double deflection, double angular, bool ascii);
void write_brep_file(const Shape& a, rust::Str path);

// STEP as an assembly: the product structure of a file, read through the
// document layer (names, colours, which part is placed where and how often)
struct ProductData {
  std::int64_t key = 0;
  std::string name;
  bool is_assembly = false;
  std::string colour;
  TopoDS_Shape shape;
};

struct ChildData {
  std::size_t parent = 0;
  std::size_t product = 0;
  std::string name;
  double matrix[9] = {1, 0, 0, 0, 1, 0, 0, 0, 1};
  double translation[3] = {0, 0, 0};
  double scale = 1.0;
  bool negative = false;
};

class StepModel {
 public:
  std::vector<ProductData> products;
  std::vector<ChildData> children;
  std::vector<std::size_t> roots;
};
std::unique_ptr<StepModel> read_step_model(rust::Str path);
std::size_t model_product_count(const StepModel& m);
StepProduct model_product(const StepModel& m, std::size_t index);
std::size_t model_child_count(const StepModel& m);
StepChild model_child(const StepModel& m, std::size_t index);
rust::Vec<std::size_t> model_roots(const StepModel& m);
std::unique_ptr<Shape> model_shape(const StepModel& m, std::size_t product);
std::unique_ptr<Shape> transformed_copy(const Shape& a, rust::Slice<const double> matrix,
                                        rust::Slice<const double> translation);

// STEP written with a product structure (the writing half, through the same
// document layer): parts with names and colours, assemblies whose components
// are placements of those parts (NEXT_ASSEMBLY_USAGE_OCCURRENCE in the file).
// The document lives behind a pointer so this header needs none of its types.
class StepOut {
 public:
  struct Doc;
  std::unique_ptr<Doc> doc;
  StepOut();
  ~StepOut();
};
std::unique_ptr<StepOut> step_out_new();
std::size_t step_out_part(StepOut& out, const Shape& shape, rust::Str name, rust::Str colour);
std::size_t step_out_assembly(StepOut& out, rust::Str name);
void step_out_component(StepOut& out, std::size_t assembly, std::size_t product,
                        rust::Slice<const double> matrix, rust::Slice<const double> translation,
                        rust::Str name);
void step_out_write(const StepOut& out, rust::Str path, bool inch);

// serialisation
rust::String write_brep(const Shape& a);
std::unique_ptr<Shape> read_brep(rust::Str text);

// face parameters (sculpt skin on a B-rep body)
rust::Vec<double> face_uv_bounds(const Shape& face);
rust::Vec<double> face_eval(const Shape& face, double u, double v);
rust::Vec<double> face_project(const Shape& face, double x, double y, double z);
rust::Vec<double> face_eval_many(const Shape& face, rust::Slice<const double> uv);
rust::Vec<double> face_project_many(const Shape& face, rust::Slice<const double> xyz);
rust::Vec<std::uint8_t> face_contains_many(const Shape& face, rust::Slice<const double> xyz);
rust::Vec<std::uint8_t> face_inside_uv_many(const Shape& face, rust::Slice<const double> uv);
rust::Vec<double> face_uv_nodes(const Shape& a, std::size_t index);
rust::Vec<std::uint32_t> face_uv_triangles(const Shape& a, std::size_t index);

// surfaces (F13.6, surface.cpp)
std::size_t free_edge_count(const Shape& a);
std::unique_ptr<Shape> sew_faces(const Shape& a, double tolerance);
std::unique_ptr<Shape> solid_from_shell(const Shape& a);
std::unique_ptr<Shape> fill_edges(const Shape& edges);
std::unique_ptr<Shape> extend_faces(const Shape& a, double length);
std::unique_ptr<Shape> thicken_surface(const Shape& a, double offset);
std::unique_ptr<Shape> pipe_surface(const Shape& profile, const Shape& path);
std::unique_ptr<Shape> trim_surface(const Shape& surface, const Shape& tool, bool keep_inside);

// face functions and non-uniform scale (faces.cpp)
std::unique_ptr<Shape> delete_faces(const Shape& body, rust::Slice<const std::int32_t> faces);
std::unique_ptr<Shape> scale_axes(const Shape& a, double sx, double sy, double sz, double ox,
                                  double oy, double oz);
rust::Vec<std::int64_t> face_lineage(const Shape& before, rust::Slice<const std::int64_t> made,
                                     rust::Slice<const std::int64_t> changed, const Shape& after,
                                     std::int64_t id);
std::unique_ptr<Shape> offset_faces(const Shape& body, rust::Slice<const std::int32_t> faces,
                                    rust::Slice<const double> by);
std::unique_ptr<Shape> replace_face_by(const Shape& body, std::int32_t face, const Shape& target);
std::unique_ptr<Shape> face_section(const Shape& face, const Shape& tool);
// a flat face rolled onto a cylinder (wrap.cpp)
std::unique_ptr<Shape> wrap_on_cylinder(const Shape& face, rust::Slice<const double> frame,
                                        double radius, bool reverse);
std::unique_ptr<Shape> bend_body(const Shape& body, rust::Slice<const double> frame, double radius,
                                 double angle);

// sweeps and lofts with more control (sweeps.cpp)
EdgeStart edge_point_at(const Shape& edge, double fraction);
std::unique_ptr<Shape> loft_ex(const ShapeList& profiles, bool solid, bool ruled, bool closed,
                               std::int32_t continuity, bool smoothing);
std::unique_ptr<Shape> rail_sweep(const ShapeList& profiles, const Shape& rail1, const Shape& rail2,
                                  bool solid);
Vec3 sweep_fold(const Shape& profile, const Shape& path, double twist);
std::unique_ptr<Shape> guided_sweep(const Shape& profile, const Shape& path, const Shape& guide,
                                    std::int32_t mode, double twist);

}  // namespace sf
