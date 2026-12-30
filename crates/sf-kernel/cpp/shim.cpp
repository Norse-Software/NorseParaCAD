// C++ side of the OpenCASCADE bridge. See shim.h.

#include "sf-kernel/cpp/shim.h"
#include "sf-kernel/src/ffi.rs.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <deque>
#include <mutex>
#include <sstream>
#include <stdexcept>
#include <string>

#include <BOPAlgo_Options.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Splitter.hxx>
#include <BRepPrimAPI_MakeHalfSpace.hxx>
#include <BRep_Tool.hxx>
#include <Precision.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <limits>
#include <ElSLib.hxx>
#include <GCPnts_QuasiUniformDeflection.hxx>
#include <GCPnts_UniformDeflection.hxx>
#include <GeomAbs_CurveType.hxx>
#include <GeomAPI_PointsToBSpline.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BezierCurve.hxx>
#include <TColStd_Array1OfReal.hxx>
#include <TColgp_Array1OfPnt.hxx>
#include <TopAbs_State.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Elips.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepBndLib.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_TransitionMode.hxx>
#include <BRepOffsetAPI_DraftAngle.hxx>
#include <BRepOffsetAPI_MakePipe.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <BRepLib.hxx>
#include <GCE2d_MakeSegment.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <gp_Ax3.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <GeomAbs_SurfaceType.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <gp_Pln.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepFilletAPI_MakeChamfer.hxx>
#include <BRepFilletAPI_MakeFillet.hxx>
#include <BRepGProp.hxx>
#include <BRepGProp_Face.hxx>
#include <Geom2d_Curve.hxx>
#include <BRepOffsetAPI_MakeThickSolid.hxx>
#include <BRepOffset_MakeOffset.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakeCone.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <BRepPrimAPI_MakeSphere.hxx>
#include <BRepPrimAPI_MakeTorus.hxx>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRepOffsetAPI_MakeOffset.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GCPnts_TangentialDeflection.hxx>
#include <GProp_GProps.hxx>
#include <IFSelect_ReturnStatus.hxx>
#include <IGESControl_Controller.hxx>
#include <IGESControl_Reader.hxx>
#include <IGESControl_Writer.hxx>
#include <IMeshTools_Parameters.hxx>
#include <Interface_Static.hxx>
#include <Message.hxx>
#include <Message_Messenger.hxx>
#include <Message_PrinterOStream.hxx>
#include <Poly_Triangle.hxx>
#include <Poly_Triangulation.hxx>
#include <STEPControl_Reader.hxx>
#include <STEPControl_Writer.hxx>
#include <StlAPI_Writer.hxx>
#include <TopLoc_Location.hxx>
#include <GProp_GProps.hxx>
#include <GeomAbs_JoinType.hxx>
#include <ShapeFix_Face.hxx>
#include <ShapeFix_Shape.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <Standard_Failure.hxx>
#include <TopAbs_ShapeEnum.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <TopTools_IndexedDataMapOfShapeListOfShape.hxx>
#include <gp_Cone.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TopTools_ListOfShape.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <gp_Ax1.hxx>
#include <gp_Ax2.hxx>
#include <gp_Ax3.hxx>
#include <HLRAlgo_Projector.hxx>
#include <HLRBRep_HLRToShape.hxx>
#include <HLRBRep_Algo.hxx>
#include <gp_Circ.hxx>
#include <gp_Dir.hxx>
#include <gp_Pnt.hxx>
#include <gp_Trsf.hxx>
#include <gp_Vec.hxx>

namespace sf {

namespace {

[[noreturn]] void fail(const std::string& message) { throw std::runtime_error(message); }

// OpenCASCADE throws its own exception type; turn it into one with a message.
template <typename F>
auto guarded(F&& f) -> decltype(f()) {
  try {
    return f();
  } catch (const Standard_Failure& e) {
    const char* text = e.GetMessageString();
    std::string name = e.DynamicType()->Name();
    fail(text != nullptr && *text != '\0' ? std::string(text) : name);
  }
}

std::unique_ptr<Shape> wrap(const TopoDS_Shape& s) { return std::make_unique<Shape>(s); }

gp_Pnt pnt(double x, double y, double z) { return gp_Pnt(x, y, z); }
gp_Dir dir(double x, double y, double z) { return gp_Dir(x, y, z); }

bool valid(const TopoDS_Shape& s) { return !s.IsNull(); }

// All sub-shapes of one kind, each once, in first-met order. The order matters:
// naming hangs off it, and it is the order the old kernel listed them in.
TopTools_IndexedMapOfShape explore(const TopoDS_Shape& s, TopAbs_ShapeEnum kind) {
  TopTools_IndexedMapOfShape found;
  TopExp::MapShapes(s, kind, found);
  return found;
}

std::vector<TopoDS_Shape> pieces_of(const TopoDS_Shape& s) {
  std::vector<TopoDS_Shape> out;
  if (s.IsNull()) return out;
  if (s.ShapeType() != TopAbs_COMPOUND) {
    out.push_back(s);
    return out;
  }
  std::deque<TopoDS_Shape> pending{s};
  while (!pending.empty()) {
    TopoDS_Shape here = pending.front();
    pending.pop_front();
    for (TopoDS_Iterator it(here); it.More(); it.Next()) {
      const TopoDS_Shape& child = it.Value();
      if (child.ShapeType() == TopAbs_COMPOUND) {
        pending.push_back(child);
      } else {
        out.push_back(child);
      }
    }
  }
  return out;
}

std::vector<TopoDS_Shape> measured_pieces(const TopoDS_Shape& s) {
  if (s.ShapeType() == TopAbs_COMPOUND) {
    auto found = pieces_of(s);
    if (found.size() > 1) return found;
  }
  return {s};
}

// A free-form (spline) face is integrated by the fixed-order rule with an error that is
// negligible for the smooth surfaces of a loft but visible (a percent) for the rational splines a
// stretched cylinder turns into. For a shape that has such a face the adaptive rule is run as
// well, and used when the two differ by more than a hundred-thousandth: the fixed rule stays
// the answer wherever it is good, so the numbers the old kernel gave are not moved.
bool has_freeform_face(const TopoDS_Shape& s) {
  for (TopExp_Explorer e(s, TopAbs_FACE); e.More(); e.Next()) {
    const GeomAbs_SurfaceType t = BRepAdaptor_Surface(TopoDS::Face(e.Current())).GetType();
    if (t == GeomAbs_BSplineSurface || t == GeomAbs_BezierSurface) return true;
  }
  return false;
}

void volume_props(const TopoDS_Shape& s, GProp_GProps& props) {
  BRepGProp::VolumeProperties(s, props);
  if (!has_freeform_face(s)) return;
  GProp_GProps fine;
  BRepGProp::VolumeProperties(s, fine, 1e-9, false, false);
  if (std::abs(fine.Mass() - props.Mass()) > 1e-5 * std::abs(fine.Mass())) props = fine;
}

double volume_of(const TopoDS_Shape& s) {
  GProp_GProps props;
  volume_props(s, props);
  return props.Mass();
}

double area_of(const TopoDS_Shape& s) {
  GProp_GProps props;
  BRepGProp::SurfaceProperties(s, props);
  if (has_freeform_face(s)) {
    GProp_GProps fine;
    BRepGProp::SurfaceProperties(s, fine, 1e-9, false);
    if (std::abs(fine.Mass() - props.Mass()) > 1e-5 * std::abs(fine.Mass())) props = fine;
  }
  return props.Mass();
}

TopoDS_Shape healed(const TopoDS_Shape& s) {
  try {
    TopoDS_Shape work = BRepBuilderAPI_Copy(s).Shape();
    ShapeFix_Shape fixer(work);
    fixer.Perform();
    TopoDS_Shape fixed = fixer.Shape();
    return valid(fixed) ? fixed : s;
  } catch (const Standard_Failure&) {
    return s;
  }
}

bool is_valid_solid(const TopoDS_Shape& s) { return BRepCheck_Analyzer(s).IsValid(); }

TopoDS_Shape checked(const TopoDS_Shape& s, const std::string& what) {
  if (!valid(s)) fail(what + " produced no geometry");
  TopoDS_Shape out = s;
  if (!is_valid_solid(out)) {
    out = healed(out);
    if (!is_valid_solid(out)) fail(what + " produced an invalid solid");
  }
  return out;
}

TopoDS_Shape transformed(const TopoDS_Shape& s, const gp_Trsf& t) {
  return BRepBuilderAPI_Transform(s, t, true).Shape();
}

std::vector<TopoDS_Shape> pick(const TopoDS_Shape& s, TopAbs_ShapeEnum kind,
                               rust::Slice<const std::int32_t> indices, const char* what) {
  TopTools_IndexedMapOfShape all = explore(s, kind);
  std::vector<TopoDS_Shape> out;
  for (std::int32_t i : indices) {
    if (i < 0 || i >= all.Extent()) fail(std::string(what) + " index out of range");
    out.push_back(all.FindKey(i + 1));
  }
  return out;
}

std::string fixed3(double x) {
  char buf[64];
  std::snprintf(buf, sizeof buf, "%.3f", x);
  return buf;
}

Vec3 vec3(double x, double y, double z) { return Vec3{x, y, z}; }

}  // namespace

namespace {
bool g_parallel_mesh = true;
}

void init(bool parallel_booleans, bool parallel_mesh, bool verbose) {
  // Left to itself OpenCASCADE runs a boolean on one core. The old app switched
  // it on (result identical to the last decimal) unless told not to.
  if (parallel_booleans) BOPAlgo_Options::SetParallelMode(true);
  // Meshing, which is most of what drawing a body costs, runs across cores too.
  g_parallel_mesh = parallel_mesh;
  BRepMesh_IncrementalMesh::SetParallelDefault(parallel_mesh);
  // OpenCASCADE prints transfer statistics to the terminal on every file it
  // reads or writes. A library must not; ask for them with NORSE_PARACAD_OCCT_LOG.
  if (!verbose) {
    Message::DefaultMessenger()->RemovePrinters(STANDARD_TYPE(Message_PrinterOStream));
  }
}

std::unique_ptr<Shape> shape_null() { return std::make_unique<Shape>(); }
std::unique_ptr<Shape> clone_shape(const Shape& a) { return wrap(a.s); }
bool is_null(const Shape& a) { return a.s.IsNull(); }

bool same_shape(const Shape& a, const Shape& b) {
  if (a.s.IsNull() || b.s.IsNull()) return false;
  if (a.s.IsEqual(b.s)) return true;
  if (a.s.ShapeType() != TopAbs_COMPOUND || b.s.ShapeType() != TopAbs_COMPOUND) return false;
  // a compound is compared by what it holds, one level down
  TopoDS_Iterator left(a.s), right(b.s);
  while (left.More() && right.More()) {
    if (!left.Value().IsEqual(right.Value())) return false;
    left.Next();
    right.Next();
  }
  return !left.More() && !right.More();
}

std::int32_t shape_type(const Shape& a) {
  return a.s.IsNull() ? -1 : static_cast<std::int32_t>(a.s.ShapeType());
}

std::unique_ptr<ShapeList> list_new() { return std::make_unique<ShapeList>(); }
void list_push(ShapeList& list, const Shape& s) { list.v.push_back(s.s); }
std::size_t list_len(const ShapeList& list) { return list.v.size(); }
std::unique_ptr<Shape> list_get(const ShapeList& list, std::size_t i) {
  if (i >= list.v.size()) fail("list index out of range");
  return wrap(list.v[i]);
}

std::unique_ptr<Shape> make_box(double dx, double dy, double dz, double ox, double oy, double oz) {
  return guarded([&] { return wrap(BRepPrimAPI_MakeBox(pnt(ox, oy, oz), dx, dy, dz).Shape()); });
}

std::unique_ptr<Shape> make_cylinder(double r, double h, double ox, double oy, double oz,
                                     double ax, double ay, double az) {
  return guarded([&] {
    gp_Ax2 ax2(pnt(ox, oy, oz), dir(ax, ay, az));
    return wrap(BRepPrimAPI_MakeCylinder(ax2, r, h).Shape());
  });
}

std::unique_ptr<Shape> make_cone(double r1, double r2, double h, double ox, double oy, double oz,
                                 double ax, double ay, double az) {
  return guarded([&] {
    gp_Ax2 ax2(pnt(ox, oy, oz), dir(ax, ay, az));
    return wrap(BRepPrimAPI_MakeCone(ax2, r1, r2, h).Shape());
  });
}

std::unique_ptr<Shape> make_sphere(double r, double ox, double oy, double oz) {
  return guarded([&] { return wrap(BRepPrimAPI_MakeSphere(pnt(ox, oy, oz), r).Shape()); });
}

std::unique_ptr<Shape> make_torus(double r1, double r2, double ox, double oy, double oz,
                                  double ax, double ay, double az) {
  return guarded([&] {
    gp_Ax2 ax2(pnt(ox, oy, oz), dir(ax, ay, az));
    return wrap(BRepPrimAPI_MakeTorus(ax2, r1, r2).Shape());
  });
}

std::unique_ptr<Shape> polygon_face(rust::Slice<const double> xyz) {
  return guarded([&] {
    if (xyz.size() < 9 || xyz.size() % 3 != 0) fail("a polygon needs at least three points");
    BRepBuilderAPI_MakePolygon polygon;
    for (std::size_t i = 0; i + 2 < xyz.size(); i += 3) polygon.Add(pnt(xyz[i], xyz[i + 1], xyz[i + 2]));
    polygon.Close();
    if (!polygon.IsDone()) fail("could not make the polygon");
    BRepBuilderAPI_MakeFace face(polygon.Wire());
    if (!face.IsDone()) fail("the polygon is not flat, so it has no face");
    return wrap(face.Face());
  });
}

// A flat face bounded by a polygon, with polygonal holes. `counts` says how many
// points each polygon has: the outline first, then each hole.
std::unique_ptr<Shape> polygon_face_with_holes(rust::Slice<const double> xyz,
                                               rust::Slice<const std::uint32_t> counts) {
  return guarded([&] {
    if (counts.empty()) fail("a face needs an outline");
    std::size_t at = 0;
    auto wire = [&](std::uint32_t n) {
      if (n < 3 || at + 3 * static_cast<std::size_t>(n) > xyz.size()) fail("a polygon needs at least three points");
      BRepBuilderAPI_MakePolygon polygon;
      for (std::uint32_t i = 0; i < n; ++i, at += 3) polygon.Add(pnt(xyz[at], xyz[at + 1], xyz[at + 2]));
      polygon.Close();
      if (!polygon.IsDone()) fail("could not make the polygon");
      return polygon.Wire();
    };
    BRepBuilderAPI_MakeFace face(wire(counts[0]));
    if (!face.IsDone()) fail("the outline is not flat, so it has no face");
    for (std::size_t i = 1; i < counts.size(); ++i) face.Add(wire(counts[i]));
    // holes must run the other way round from the outline
    ShapeFix_Face fixer(face.Face());
    fixer.FixOrientation();
    fixer.Perform();
    return wrap(fixer.Face());
  });
}

std::unique_ptr<Shape> circle_face(double cx, double cy, double cz, double nx, double ny,
                                   double nz, double r) {
  return guarded([&] {
    gp_Ax2 ax2(pnt(cx, cy, cz), dir(nx, ny, nz));
    BRepBuilderAPI_MakeEdge edge(gp_Circ(ax2, r));
    BRepBuilderAPI_MakeWire wire(edge.Edge());
    BRepBuilderAPI_MakeFace face(wire.Wire());
    if (!face.IsDone()) fail("could not make the circle face");
    return wrap(face.Face());
  });
}

std::unique_ptr<Shape> translate(const Shape& a, double dx, double dy, double dz) {
  return guarded([&] {
    gp_Trsf t;
    t.SetTranslation(gp_Vec(dx, dy, dz));
    return wrap(transformed(a.s, t));
  });
}

// The transformation that takes what is drawn about the origin to stand in the frame with this
// origin, this Z and this X: coordinates in that frame become global ones.
std::unique_ptr<Shape> place_frame(const Shape& a, double ox, double oy, double oz, double zx,
                                   double zy, double zz, double xx, double xy, double xz) {
  return guarded([&] {
    const gp_Ax3 target(pnt(ox, oy, oz), dir(zx, zy, zz), dir(xx, xy, xz));
    gp_Trsf t;
    t.SetTransformation(target, gp_Ax3());
    return wrap(transformed(a.s, t));
  });
}

// A profile carried along a path with the frame corrected so that it stays upright.
std::unique_ptr<Shape> sweep_pipe(const Shape& profile_wire, const Shape& path_wire) {
  return guarded([&] {
    if (path_wire.s.IsNull() || path_wire.s.ShapeType() != TopAbs_WIRE) fail("the sweep path is not a wire");
    if (profile_wire.s.IsNull() || profile_wire.s.ShapeType() != TopAbs_WIRE) {
      fail("the profile has no outline to sweep");
    }
    BRepOffsetAPI_MakePipeShell shell(TopoDS::Wire(path_wire.s));
    shell.SetMode(false);
    shell.Add(TopoDS::Wire(profile_wire.s), false, false);
    shell.Build();
    if (!shell.IsDone()) fail("the sweep failed");
    shell.MakeSolid();
    return wrap(shell.Shape());
  });
}

// A helix round Z, drawn as a straight line on the unrolled cylinder and wrapped back round.
std::unique_ptr<Shape> helix_wire(double radius, double pitch, double height) {
  return guarded([&] {
    Handle(Geom_CylindricalSurface) surface = new Geom_CylindricalSurface(gp_Ax3(), radius);
    const double turns = height / pitch;
    Handle(Geom2d_TrimmedCurve) line =
        GCE2d_MakeSegment(gp_Pnt2d(0.0, 0.0), gp_Pnt2d(2.0 * M_PI * turns, height)).Value();
    BRepBuilderAPI_MakeEdge edge(line, surface);
    if (!edge.IsDone()) fail("the helix could not be made");
    BRepLib::BuildCurves3d(edge.Edge());
    return wrap(BRepBuilderAPI_MakeWire(edge.Edge()).Wire());
  });
}

// A thread ridge: a trapezoid in the plane through the Z axis (inner side at radius `r_in` and
// `w_in` wide, outer side at `r_out` and `w_out` wide) carried once round and up for every
// `pitch`, `length` in all, from z = 0. The profile keeps to the plane through the axis (the
// binormal is held along Z), as a thread's does.
std::unique_ptr<Shape> thread_ridge(double r_in, double r_out, double w_in, double w_out,
                                    double pitch, double length) {
  return guarded([&] {
    if (!(r_in > 0.0 && r_out > r_in && w_in > 0.0 && w_out > 0.0 && pitch > 0.0 && length > 0.0)) {
      fail("a thread needs positive sizes, the outer radius above the inner");
    }
    BRepBuilderAPI_MakePolygon poly;
    poly.Add(gp_Pnt(r_in, 0.0, -w_in / 2.0));
    poly.Add(gp_Pnt(r_out, 0.0, -w_out / 2.0));
    poly.Add(gp_Pnt(r_out, 0.0, w_out / 2.0));
    poly.Add(gp_Pnt(r_in, 0.0, w_in / 2.0));
    poly.Close();
    if (!poly.IsDone()) fail("the thread profile could not be made");
    Handle(Geom_CylindricalSurface) surface = new Geom_CylindricalSurface(gp_Ax3(), r_in);
    Handle(Geom2d_TrimmedCurve) line = GCE2d_MakeSegment(
        gp_Pnt2d(0.0, 0.0), gp_Pnt2d(2.0 * M_PI * (length / pitch), length)).Value();
    BRepBuilderAPI_MakeEdge edge(line, surface);
    if (!edge.IsDone()) fail("the thread's helix could not be made");
    BRepLib::BuildCurves3d(edge.Edge());
    BRepOffsetAPI_MakePipeShell shell(BRepBuilderAPI_MakeWire(edge.Edge()).Wire());
    shell.SetMode(gp_Dir(0.0, 0.0, 1.0));
    shell.Add(poly.Wire(), false, false);
    shell.Build();
    if (!shell.IsDone()) fail("the thread could not be swept");
    shell.MakeSolid();
    return wrap(shell.Shape());
  });
}

// A coil: a wire (a circle of radius `a`, or a rectangle `a` wide radially and `b` tall along the
// axis) carried along a helix of centre radius `radius` and `pitch` for `turns` turns, from
// (radius, 0, 0) up the +Z axis. The profile stays in the plane through the axis (binormal held
// along Z), so the volume is the profile's area times 2 pi radius times turns. A left-handed coil
// is the right-handed one mirrored in the XZ plane. With `flat_ends` the solid is cut between the
// planes z = 0 and z = pitch * turns, the two ends of the helix.
std::unique_ptr<Shape> coil_solid(std::int32_t kind, double a, double b, double radius,
                                  double pitch, double turns, bool left, bool flat_ends) {
  return guarded([&] {
    if (!(kind == 0 || kind == 1)) fail("a coil's wire is round (0) or rectangular (1)");
    if (!(a > 0.0 && (kind == 0 || b > 0.0) && radius > 0.0 && pitch > 0.0 && turns > 0.0)) {
      fail("a coil needs positive sizes");
    }
    const double half_radial = kind == 0 ? a : a / 2.0;
    const double half_axial = kind == 0 ? a : b / 2.0;
    if (!(radius > half_radial)) fail("the coil's radius must exceed half the wire's width");
    if (!(2.0 * half_axial < pitch)) fail("the wire is as tall as the pitch, so the turns would overlap");
    const double height = pitch * turns;
    TopoDS_Wire profile;
    if (kind == 0) {
      BRepBuilderAPI_MakeEdge circle(gp_Circ(gp_Ax2(pnt(radius, 0.0, 0.0), dir(0.0, 1.0, 0.0)), a));
      profile = BRepBuilderAPI_MakeWire(circle.Edge()).Wire();
    } else {
      BRepBuilderAPI_MakePolygon poly;
      poly.Add(gp_Pnt(radius - a / 2.0, 0.0, -b / 2.0));
      poly.Add(gp_Pnt(radius + a / 2.0, 0.0, -b / 2.0));
      poly.Add(gp_Pnt(radius + a / 2.0, 0.0, b / 2.0));
      poly.Add(gp_Pnt(radius - a / 2.0, 0.0, b / 2.0));
      poly.Close();
      if (!poly.IsDone()) fail("the coil's profile could not be made");
      profile = poly.Wire();
    }
    Handle(Geom_CylindricalSurface) surface = new Geom_CylindricalSurface(gp_Ax3(), radius);
    Handle(Geom2d_TrimmedCurve) line =
        GCE2d_MakeSegment(gp_Pnt2d(0.0, 0.0), gp_Pnt2d(2.0 * M_PI * turns, height)).Value();
    BRepBuilderAPI_MakeEdge edge(line, surface);
    if (!edge.IsDone()) fail("the coil's helix could not be made");
    BRepLib::BuildCurves3d(edge.Edge());
    BRepOffsetAPI_MakePipeShell shell(BRepBuilderAPI_MakeWire(edge.Edge()).Wire());
    shell.SetMode(gp_Dir(0.0, 0.0, 1.0));
    shell.Add(profile, false, false);
    shell.Build();
    if (!shell.IsDone()) fail("the coil could not be swept");
    shell.MakeSolid();
    TopoDS_Shape result = shell.Shape();
    if (flat_ends) {
      TopoDS_Shape block = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)),
                                                    radius + half_radial + 1.0, height).Shape();
      BRepAlgoAPI_Common common(result, block);
      if (!common.IsDone()) fail("the coil's ends could not be ground flat");
      result = common.Shape();
    }
    if (left) {
      gp_Trsf t;
      t.SetMirror(gp_Ax2(gp_Pnt(0, 0, 0), gp_Dir(0, 1, 0), gp_Dir(1, 0, 0)));
      result = transformed(result, t);
    }
    return wrap(result);
  });
}

std::unique_ptr<Shape> rotate(const Shape& a, double ox, double oy, double oz, double ax,
                              double ay, double az, double radians) {
  return guarded([&] {
    gp_Trsf t;
    t.SetRotation(gp_Ax1(pnt(ox, oy, oz), dir(ax, ay, az)), radians);
    return wrap(transformed(a.s, t));
  });
}

std::unique_ptr<Shape> scale(const Shape& a, double factor, double ax, double ay, double az) {
  return guarded([&] {
    gp_Trsf t;
    t.SetScale(pnt(ax, ay, az), factor);
    return wrap(transformed(a.s, t));
  });
}

std::unique_ptr<Shape> mirror(const Shape& a, double ox, double oy, double oz, double nx,
                              double ny, double nz, double xx, double xy, double xz) {
  return guarded([&] {
    gp_Trsf t;
    t.SetMirror(gp_Ax2(pnt(ox, oy, oz), dir(nx, ny, nz), dir(xx, xy, xz)));
    return wrap(transformed(a.s, t));
  });
}

// The shape moved so that the plane through `o` with normal `n` becomes the world XY plane. Real
// geometry is moved, not projected: lines stay lines and circles stay circles.
std::unique_ptr<Shape> to_xy(const Shape& a, double ox, double oy, double oz, double nx, double ny,
                             double nz) {
  return guarded([&] {
    gp_Trsf t;
    t.SetTransformation(gp_Ax3(pnt(ox, oy, oz), dir(nx, ny, nz)));
    return wrap(transformed(a.s, t));
  });
}

// The outline of a face, as opposed to its holes.
std::unique_ptr<Shape> outer_wire(const Shape& face) {
  return guarded([&] {
    if (face.s.IsNull() || face.s.ShapeType() != TopAbs_FACE) fail("only a face has an outer wire");
    return wrap(BRepTools::OuterWire(TopoDS::Face(face.s)));
  });
}

// A flat face bounded by a wire, in whatever plane the wire lies in.
std::unique_ptr<Shape> face_of_wire(const Shape& wire) {
  return guarded([&] {
    if (wire.s.IsNull() || wire.s.ShapeType() != TopAbs_WIRE) fail("a face needs a wire");
    BRepBuilderAPI_MakeFace maker(TopoDS::Wire(wire.s), Standard_True);
    if (!maker.IsDone()) fail("the wire does not bound a flat face");
    return wrap(maker.Face());
  });
}

// A closed flat wire offset by `value` (positive or negative, so which way it goes is the
// caller's to find out), with round corners. The result may be a wire or several.
std::unique_ptr<Shape> offset_wire(const Shape& wire, double value) {
  return guarded([&] {
    if (wire.s.IsNull() || wire.s.ShapeType() != TopAbs_WIRE) fail("only a wire can be offset");
    BRepOffsetAPI_MakeOffset maker;
    maker.Init(GeomAbs_Arc, Standard_False);
    maker.AddWire(TopoDS::Wire(wire.s));
    maker.Perform(value);
    if (!maker.IsDone()) fail("the offset could not be made");
    return wrap(maker.Shape());
  });
}

// The edges of a wire in the order it is walked, with the orientation each has in it.
std::unique_ptr<ShapeList> wire_edges(const Shape& wire) {
  auto list = std::make_unique<ShapeList>();
  guarded([&] {
    if (wire.s.IsNull() || wire.s.ShapeType() != TopAbs_WIRE) fail("only a wire has edges in order");
    try {
      for (BRepTools_WireExplorer e(TopoDS::Wire(wire.s)); e.More(); e.Next()) list->v.push_back(e.Current());
    } catch (...) {
      list->v.clear();
    }
    if (list->v.empty()) {
      const TopTools_IndexedMapOfShape all = explore(wire.s, TopAbs_EDGE);
      for (int i = 1; i <= all.Extent(); ++i) list->v.push_back(all(i));
    }
    return 0;
  });
  return list;
}

// Where an edge is entered when it is walked in its own orientation, and which way it points
// there (the tangent of the curve, not turned round for a reversed edge).
EdgeStart edge_start(const Shape& edge) {
  return guarded([&] {
    EdgeStart out{};
    out.found = false;
    if (edge.s.IsNull() || edge.s.ShapeType() != TopAbs_EDGE) return out;
    BRepAdaptor_Curve curve(TopoDS::Edge(edge.s));
    const bool reversed = edge.s.Orientation() == TopAbs_REVERSED;
    const double parameter = reversed ? curve.LastParameter() : curve.FirstParameter();
    gp_Pnt p;
    gp_Vec t;
    curve.D1(parameter, p, t);
    out.found = true;
    out.point = vec3(p.X(), p.Y(), p.Z());
    out.tangent = vec3(t.X(), t.Y(), t.Z());
    return out;
  });
}


// ------------------------------------------------------- drawing: lines of a view

namespace {

// An edge as points, curves broken into straight pieces no further than `deflection` from the
// curve. The sampler that spaces points evenly answers a smooth spline with its two ends, a
// straight chord that can be far from the curve; a curve that is not a line and came back as two
// points is sampled again by the sampler that keeps the deflection.
std::vector<gp_Pnt> sample_edge(const TopoDS_Edge& edge, double deflection, bool refine) {
  BRepAdaptor_Curve curve(edge);
  std::vector<gp_Pnt> points;
  GCPnts_QuasiUniformDeflection sampler(curve, deflection);
  if (sampler.IsDone() && sampler.NbPoints() >= 2) {
    for (int i = 1; i <= sampler.NbPoints(); ++i) points.push_back(sampler.Value(i));
    if (refine && points.size() == 2 && curve.GetType() != GeomAbs_Line) {
      GCPnts_UniformDeflection again(curve, deflection);
      if (again.IsDone() && again.NbPoints() > 2) {
        points.clear();
        for (int i = 1; i <= again.NbPoints(); ++i) points.push_back(again.Value(i));
      }
    }
    return points;
  }
  points.push_back(curve.Value(curve.FirstParameter()));
  points.push_back(curve.Value(curve.LastParameter()));
  return points;
}

}  // namespace

// What a solid looks like from a direction, hidden lines removed by the exact algorithm: the
// polylines of the visible edges, the outlines of curved faces, optionally the tangent edges
// and the hidden ones, flattened onto the projection plane (x across the page, y up it). `out`
// points out of the paper towards the viewer and `xdir` across the page to the right.
// kinds: 0 visible, 1 outline, 2 smooth, 3 hidden.
Lines hlr_project(const Shape& shape, Vec3 out, Vec3 xdir, bool hidden, bool tangents, bool refine) {
  return guarded([&] {
    if (shape.s.IsNull()) fail("there is no geometry to draw");
    gp_Ax2 frame(gp_Pnt(0, 0, 0), gp_Dir(out.x, out.y, out.z), gp_Dir(xdir.x, xdir.y, xdir.z));
    Handle(HLRBRep_Algo) algo = new HLRBRep_Algo();
    algo->Add(shape.s);
    algo->Projector(HLRAlgo_Projector(frame));
    algo->Update();
    algo->Hide();
    HLRBRep_HLRToShape result(algo);
    Lines lines;
    auto take = [&](const TopoDS_Shape& compound, uint8_t kind) {
      if (compound.IsNull()) return;
      TopTools_IndexedMapOfShape edges;
      TopExp::MapShapes(compound, TopAbs_EDGE, edges);
      for (int i = 1; i <= edges.Extent(); ++i) {
        std::vector<gp_Pnt> points;
        try {
          points = sample_edge(TopoDS::Edge(edges.FindKey(i)), 0.02, refine);
        } catch (...) {
          continue;
        }
        if (points.size() < 2) continue;
        lines.kinds.push_back(kind);
        lines.counts.push_back(static_cast<uint32_t>(points.size()));
        for (const gp_Pnt& p : points) {
          lines.coords.push_back(p.X());
          lines.coords.push_back(p.Y());
        }
      }
    };
    take(result.VCompound(), 0);
    take(result.OutLineVCompound(), 1);
    if (tangents) take(result.Rg1LineVCompound(), 2);
    if (hidden) {
      take(result.HCompound(), 3);
      take(result.OutLineHCompound(), 3);
    }
    return lines;
  });
}

// The wires of a face as 3D points, walked the way each wire runs through its edges: an edge the
// wire takes backwards is read backwards, or the outline doubles back on itself there.
Lines wire_points(const Shape& face, bool refine) {
  return guarded([&] {
    Lines lines;
    TopTools_IndexedMapOfShape wires;
    TopExp::MapShapes(face.s, TopAbs_WIRE, wires);
    for (int w = 1; w <= wires.Extent(); ++w) {
      std::vector<gp_Pnt> loop;
      try {
        for (BRepTools_WireExplorer walker(TopoDS::Wire(wires.FindKey(w))); walker.More();
             walker.Next()) {
          std::vector<gp_Pnt> piece = sample_edge(walker.Current(), 0.02, refine);
          if (walker.Current().Orientation() == TopAbs_REVERSED) std::reverse(piece.begin(), piece.end());
          loop.insert(loop.end(), piece.begin(), piece.end());
        }
      } catch (...) {
        continue;
      }
      lines.kinds.push_back(0);
      lines.counts.push_back(static_cast<uint32_t>(loop.size()));
      for (const gp_Pnt& p : loop) {
        lines.coords.push_back(p.X());
        lines.coords.push_back(p.Y());
        lines.coords.push_back(p.Z());
      }
    }
    return lines;
  });
}

// The part of a shape behind the plane through `point` (the side `normal` points away from),
// found as the common part with an oversized box on that side, because a bounded solid is what
// the boolean operations are reliable with.
std::unique_ptr<Shape> behind_plane(const Shape& shape, Vec3 point, Vec3 normal, double reach) {
  return guarded([&] {
    gp_Ax2 frame(gp_Pnt(point.x, point.y, point.z), gp_Dir(normal.x, normal.y, normal.z));
    TopoDS_Shape local =
        BRepPrimAPI_MakeBox(gp_Pnt(-reach, -reach, -reach), 2 * reach, 2 * reach, reach).Shape();
    gp_Trsf trsf;
    trsf.SetTransformation(gp_Ax3(frame), gp_Ax3());
    TopoDS_Shape placed = BRepBuilderAPI_Transform(local, trsf, true).Shape();
    BRepAlgoAPI_Common common(shape.s, placed);
    common.Build();
    if (!common.IsDone() || common.Shape().IsNull()) fail("the cut line does not pass through the model");
    return wrap(common.Shape());
  });
}

// How much area two flat faces have in common: the faces of what `BRepAlgoAPI_Common` leaves of
// them, added up. Zero when the operation fails or there is nothing in common.
double shared_area(const Shape& a, const Shape& b) {
  return guarded([&] {
    try {
      BRepAlgoAPI_Common common(a.s, b.s);
      common.Build();
      if (!common.IsDone()) return 0.0;
      const TopoDS_Shape shared = common.Shape();
      if (shared.IsNull()) return 0.0;
      double total = 0.0;
      const TopTools_IndexedMapOfShape faces = explore(shared, TopAbs_FACE);
      for (int i = 1; i <= faces.Extent(); ++i) {
        GProp_GProps props;
        BRepGProp::SurfaceProperties(faces(i), props);
        total += props.Mass();
      }
      return total;
    } catch (...) {
      return 0.0;
    }
  });
}

std::unique_ptr<Shape> extrude(const Shape& profile, double vx, double vy, double vz) {
  return guarded([&] {
    BRepPrimAPI_MakePrism prism(profile.s, gp_Vec(vx, vy, vz));
    if (!prism.IsDone()) fail("extrude failed");
    return wrap(checked(prism.Shape(), "Extrude"));
  });
}

std::unique_ptr<Shape> revolve(const Shape& profile, double ox, double oy, double oz, double ax,
                               double ay, double az, double radians) {
  return guarded([&] {
    gp_Ax1 axis(pnt(ox, oy, oz), dir(ax, ay, az));
    BRepPrimAPI_MakeRevol revol(profile.s, axis, radians);
    if (!revol.IsDone()) fail("revolve failed");
    return wrap(checked(revol.Shape(), "Revolve"));
  });
}

// -------------------------------------------------------- wires and edges

std::unique_ptr<Shape> polyline_wire(rust::Slice<const double> xyz, bool closed) {
  return guarded([&] {
    if (xyz.size() < 6 || xyz.size() % 3 != 0) fail("a polyline needs at least two points");
    BRepBuilderAPI_MakePolygon polygon;
    for (std::size_t i = 0; i + 2 < xyz.size(); i += 3) polygon.Add(pnt(xyz[i], xyz[i + 1], xyz[i + 2]));
    if (closed) polygon.Close();
    if (!polygon.IsDone()) fail("could not make the polyline");
    return wrap(polygon.Wire());
  });
}

std::unique_ptr<Shape> circle_wire(double cx, double cy, double cz, double nx, double ny,
                                   double nz, double r) {
  return guarded([&] {
    BRepBuilderAPI_MakeEdge edge(gp_Circ(gp_Ax2(pnt(cx, cy, cz), dir(nx, ny, nz)), r));
    return wrap(BRepBuilderAPI_MakeWire(edge.Edge()).Wire());
  });
}

std::unique_ptr<Shape> line_edge(double x0, double y0, double z0, double x1, double y1, double z1) {
  return guarded([&] {
    BRepBuilderAPI_MakeEdge edge(pnt(x0, y0, z0), pnt(x1, y1, z1));
    if (!edge.IsDone()) fail("the two ends of the line are the same point");
    return wrap(edge.Edge());
  });
}

std::unique_ptr<Shape> arc_edge(rust::Slice<const double> p) {
  return guarded([&] {
    if (p.size() != 9) fail("an arc needs three points");
    GC_MakeArcOfCircle arc(pnt(p[0], p[1], p[2]), pnt(p[3], p[4], p[5]), pnt(p[6], p[7], p[8]));
    if (!arc.IsDone()) fail("the three points do not lie on an arc");
    return wrap(BRepBuilderAPI_MakeEdge(arc.Value()).Edge());
  });
}

std::unique_ptr<Shape> vertex_at(double x, double y, double z) {
  return guarded([&] { return wrap(BRepBuilderAPI_MakeVertex(pnt(x, y, z)).Vertex()); });
}

std::unique_ptr<Shape> wire_of(const ShapeList& edges) {
  return guarded([&] {
    BRepBuilderAPI_MakeWire maker;
    for (const auto& e : edges.v) {
      if (e.ShapeType() == TopAbs_EDGE) {
        maker.Add(TopoDS::Edge(e));
      } else if (e.ShapeType() == TopAbs_WIRE) {
        maker.Add(TopoDS::Wire(e));
      } else {
        fail("only edges and wires can be joined into a wire");
      }
      if (!maker.IsDone()) fail("the edges do not join into one wire");
    }
    if (!maker.IsDone()) fail("there is nothing to make a wire of");
    return wrap(maker.Wire());
  });
}


// ------------------------------------------- edges and faces for sketches

std::unique_ptr<Shape> circle_edge(double cx, double cy, double cz, double nx, double ny, double nz,
                                   double xx, double xy, double xz, double r) {
  return guarded([&] {
    BRepBuilderAPI_MakeEdge edge(gp_Circ(gp_Ax2(pnt(cx, cy, cz), dir(nx, ny, nz), dir(xx, xy, xz)), r));
    if (!edge.IsDone()) fail("could not make the circle");
    return wrap(edge.Edge());
  });
}

std::unique_ptr<Shape> arc_edge_angles(double cx, double cy, double cz, double nx, double ny,
                                       double nz, double xx, double xy, double xz, double r,
                                       double a0, double a1) {
  return guarded([&] {
    BRepBuilderAPI_MakeEdge edge(gp_Circ(gp_Ax2(pnt(cx, cy, cz), dir(nx, ny, nz), dir(xx, xy, xz)), r), a0, a1);
    if (!edge.IsDone()) fail("could not make the arc");
    return wrap(edge.Edge());
  });
}

// An ellipse (or an arc of one, between parametric angles a0 and a1) with the major axis along
// xdir. The major radius must not be smaller than the minor one.
std::unique_ptr<Shape> ellipse_edge(double cx, double cy, double cz, double nx, double ny, double nz,
                                    double xx, double xy, double xz, double major, double minor,
                                    double a0, double a1, bool full) {
  return guarded([&] {
    if (!(minor > 0.0) || major < minor) fail("an ellipse needs 0 < minor radius <= major radius");
    gp_Elips ellipse(gp_Ax2(pnt(cx, cy, cz), dir(nx, ny, nz), dir(xx, xy, xz)), major, minor);
    if (full) {
      BRepBuilderAPI_MakeEdge edge(ellipse);
      if (!edge.IsDone()) fail("could not make the ellipse");
      return wrap(edge.Edge());
    }
    BRepBuilderAPI_MakeEdge edge(ellipse, a0, a1);
    if (!edge.IsDone()) fail("could not make the elliptic arc");
    return wrap(edge.Edge());
  });
}

// A smooth curve through the points (an interpolating B-spline).
std::unique_ptr<Shape> spline_edge(rust::Slice<const double> xyz) {
  return guarded([&] {
    if (xyz.size() < 6 || xyz.size() % 3 != 0) fail("a spline needs at least two points");
    const int count = static_cast<int>(xyz.size() / 3);
    TColgp_Array1OfPnt points(1, count);
    for (int i = 0; i < count; ++i) points.SetValue(i + 1, pnt(xyz[3 * i], xyz[3 * i + 1], xyz[3 * i + 2]));
    GeomAPI_PointsToBSpline curve(points);
    if (!curve.IsDone()) fail("could not fit a curve through the points");
    BRepBuilderAPI_MakeEdge edge(curve.Curve());
    if (!edge.IsDone()) fail("could not make the spline");
    return wrap(edge.Edge());
  });
}

// A rational Bezier curve by its poles and their weights: a quadratic one is an exact piece of a
// conic (a parabola with weights 1, a hyperbola with a middle weight above 1).
std::unique_ptr<Shape> rational_bezier_edge(rust::Slice<const double> xyz, rust::Slice<const double> weights) {
  return guarded([&] {
    const int count = static_cast<int>(xyz.size() / 3);
    if (count < 2 || xyz.size() % 3 != 0 || weights.size() != static_cast<size_t>(count))
      fail("a Bezier curve needs at least two poles and a weight for each");
    TColgp_Array1OfPnt poles(1, count);
    TColStd_Array1OfReal w(1, count);
    for (int i = 0; i < count; ++i) {
      if (!(weights[i] > 0.0)) fail("the weights of a Bezier curve must be positive");
      poles.SetValue(i + 1, pnt(xyz[3 * i], xyz[3 * i + 1], xyz[3 * i + 2]));
      w.SetValue(i + 1, weights[i]);
    }
    Handle(Geom_BezierCurve) curve = new Geom_BezierCurve(poles, w);
    BRepBuilderAPI_MakeEdge edge(curve);
    if (!edge.IsDone()) fail("could not make the curve");
    return wrap(edge.Edge());
  });
}

// A flat face in a plane bounded by a wire, with wires cut out of it as holes.
std::unique_ptr<Shape> planar_face(double ox, double oy, double oz, double nx, double ny, double nz,
                                   const Shape& outline, const ShapeList& holes) {
  return guarded([&] {
    if (outline.s.IsNull() || outline.s.ShapeType() != TopAbs_WIRE) fail("a face needs a wire for its outline");
    BRepBuilderAPI_MakeFace maker(gp_Pln(pnt(ox, oy, oz), dir(nx, ny, nz)), TopoDS::Wire(outline.s));
    if (!maker.IsDone()) fail("could not make a face from the outline");
    TopoDS_Face face = maker.Face();
    for (const auto& hole : holes.v) {
      if (hole.IsNull() || hole.ShapeType() != TopAbs_WIRE) continue;
      BRepBuilderAPI_MakeFace addition(face);
      addition.Add(TopoDS::Wire(hole));
      if (addition.IsDone()) face = addition.Face();
    }
    ShapeFix_Face fixer(face);
    fixer.FixOrientation();
    return wrap(fixer.Face());
  });
}

// A face cut into pieces along curves lying in it.
std::unique_ptr<Shape> split_face(const Shape& host, const ShapeList& tools) {
  return guarded([&] {
    TopTools_ListOfShape arguments, cutters;
    arguments.Append(host.s);
    for (const auto& t : tools.v) cutters.Append(t);
    BRepAlgoAPI_Splitter splitter;
    splitter.SetArguments(arguments);
    splitter.SetTools(cutters);
    splitter.SetFuzzyValue(1e-7);
    splitter.SetRunParallel(false);
    splitter.Build();
    if (!splitter.IsDone()) fail("the curves could not split the face");
    return wrap(splitter.Shape());
  });
}

// Whether a point of the face's plane lies on the face.
bool face_contains(const Shape& face, double x, double y, double z) {
  return guarded([&] {
    const TopoDS_Face f = TopoDS::Face(face.s);
    BRepTopAdaptor_FClass2d classifier(f, 1e-6);
    BRepAdaptor_Surface surface(f);
    double u = 0.0, v = 0.0;
    ElSLib::Parameters(surface.Plane(), pnt(x, y, z), u, v);
    return classifier.Perform(gp_Pnt2d(u, v)) != TopAbs_OUT;
  });
}

// A point that really lies on a face, found by looking over its parameter box.
// A crescent's centre of mass falls outside it, so this is what picking and
// naming a region use.
std::int32_t curve_type(const Shape& edge) {
  return guarded([&] {
    const BRepAdaptor_Curve curve(TopoDS::Edge(edge.s));
    return static_cast<std::int32_t>(curve.GetType());
  });
}

SurfaceInfo surface_info(const Shape& face) {
  return guarded([&] {
    SurfaceInfo out{};
    const BRepAdaptor_Surface surface(TopoDS::Face(face.s));
    out.kind = static_cast<std::int32_t>(surface.GetType());
    auto vec = [](const gp_Dir& d) { return Vec3{d.X(), d.Y(), d.Z()}; };
    auto pnt = [](const gp_Pnt& p) { return Vec3{p.X(), p.Y(), p.Z()}; };
    switch (surface.GetType()) {
      case GeomAbs_Plane: {
        const gp_Ax3 ax = surface.Plane().Position();
        out.origin = pnt(ax.Location());
        out.axis = vec(ax.Direction());
        out.xdir = vec(ax.XDirection());
        break;
      }
      case GeomAbs_Cylinder: {
        const gp_Cylinder c = surface.Cylinder();
        out.origin = pnt(c.Location());
        out.axis = vec(c.Axis().Direction());
        out.xdir = vec(c.Position().XDirection());
        out.r1 = c.Radius();
        break;
      }
      case GeomAbs_Cone: {
        const gp_Cone c = surface.Cone();
        out.origin = pnt(c.Location());
        out.axis = vec(c.Axis().Direction());
        out.xdir = vec(c.Position().XDirection());
        out.r1 = c.RefRadius();
        out.r2 = c.SemiAngle();
        break;
      }
      case GeomAbs_Sphere: {
        const gp_Sphere sp = surface.Sphere();
        out.origin = pnt(sp.Location());
        out.axis = vec(sp.Position().Direction());
        out.xdir = vec(sp.Position().XDirection());
        out.r1 = sp.Radius();
        break;
      }
      case GeomAbs_Torus: {
        const gp_Torus t = surface.Torus();
        out.origin = pnt(t.Location());
        out.axis = vec(t.Axis().Direction());
        out.xdir = vec(t.Position().XDirection());
        out.r1 = t.MajorRadius();
        out.r2 = t.MinorRadius();
        break;
      }
      default:
        break;
    }
    return out;
  });
}

// For each edge, in the order `explore` lists them, the numbers of the faces it
// bounds (in the order `explore` lists faces), then -1.
rust::Vec<std::int32_t> edge_faces(const Shape& shape) {
  return guarded([&] {
    rust::Vec<std::int32_t> out;
    const TopTools_IndexedMapOfShape edges = explore(shape.s, TopAbs_EDGE);
    const TopTools_IndexedMapOfShape faces = explore(shape.s, TopAbs_FACE);
    TopTools_IndexedDataMapOfShapeListOfShape ancestors;
    TopExp::MapShapesAndAncestors(shape.s, TopAbs_EDGE, TopAbs_FACE, ancestors);
    for (int i = 1; i <= edges.Extent(); ++i) {
      const int at = ancestors.FindIndex(edges.FindKey(i));
      if (at > 0) {
        for (const TopoDS_Shape& f : ancestors.FindFromIndex(at)) {
          const int n = faces.FindIndex(f);
          if (n > 0) out.push_back(n - 1);
        }
      }
      out.push_back(-1);
    }
    return out;
  });
}

double distance_to_point(const Shape& shape, double x, double y, double z) {
  return guarded([&] {
    const TopoDS_Vertex v = BRepBuilderAPI_MakeVertex(gp_Pnt(x, y, z));
    BRepExtrema_DistShapeShape dist(v, shape.s);
    if (!dist.IsDone()) fail("could not measure the distance");
    return dist.Value();
  });
}

double shape_distance(const Shape& a, const Shape& b) {
  return guarded([&] {
    BRepExtrema_DistShapeShape dist(a.s, b.s);
    if (!dist.IsDone()) fail("could not measure the distance");
    return dist.Value();
  });
}

// The side of a face's surface that holds `keep`, as a solid.
std::unique_ptr<Shape> half_space(const Shape& face, double x, double y, double z) {
  return guarded([&] {
    BRepPrimAPI_MakeHalfSpace maker(TopoDS::Face(face.s), gp_Pnt(x, y, z));
    if (!maker.IsDone()) fail("could not build the limit from that face");
    return wrap(maker.Solid());
  });
}

// The part of `tool` between `profile` and the first time it meets `face`, the face
// carried on as the surface it lies on. Unlike a half space this stays right for a
// closed surface, where "one side" would keep the far side of the body too.
std::unique_ptr<Shape> first_hit(const Shape& tool, const Shape& face, const Shape& profile,
                                 double reach) {
  return guarded([&] {
    const Handle(Geom_Surface) surface = BRep_Tool::Surface(TopoDS::Face(face.s));
    if (surface.IsNull()) fail("that face has no surface to extrude up to");
    double u1, u2, v1, v2;
    surface->Bounds(u1, u2, v1, v2);
    const double big = std::max(20.0 * reach, 1e3);
    if (Precision::IsNegativeInfinite(u1)) u1 = -big;
    if (Precision::IsPositiveInfinite(u2)) u2 = big;
    if (Precision::IsNegativeInfinite(v1)) v1 = -big;
    if (Precision::IsPositiveInfinite(v2)) v2 = big;
    BRepBuilderAPI_MakeFace carried(surface, u1, u2, v1, v2, 1e-7);
    if (!carried.IsDone()) fail("could not carry that face on as a surface");

    TopTools_ListOfShape arguments, tools;
    arguments.Append(tool.s);
    tools.Append(carried.Face());
    BRepAlgoAPI_Splitter splitter;
    splitter.SetArguments(arguments);
    splitter.SetTools(tools);
    splitter.SetFuzzyValue(1e-7);
    splitter.SetRunParallel(false);
    splitter.Build();
    if (!splitter.IsDone()) fail("could not cut the extrusion at that face");
    const TopTools_IndexedMapOfShape pieces = explore(splitter.Shape(), TopAbs_SOLID);
    if (pieces.Extent() < 2) fail("that face does not cut the extrusion");

    int best = 0;
    double best_gap = 0.0;
    for (int i = 1; i <= pieces.Extent(); ++i) {
      BRepExtrema_DistShapeShape measure(profile.s, pieces(i));
      const double gap = measure.IsDone() ? measure.Value() : 1e30;
      if (best == 0 || gap < best_gap - 1e-9) {
        best = i;
        best_gap = gap;
      }
    }
    return wrap(pieces(best));
  });
}

std::int32_t surface_type(const Shape& face) {
  return guarded([&] {
    const BRepAdaptor_Surface surface(TopoDS::Face(face.s));
    return static_cast<std::int32_t>(surface.GetType());
  });
}

bool is_reversed(const Shape& a) { return !a.s.IsNull() && a.s.Orientation() == TopAbs_REVERSED; }

FacePlane face_plane(const Shape& face) {
  return guarded([&] {
    FacePlane out{};
    out.found = false;
    const BRepAdaptor_Surface surface(TopoDS::Face(face.s));
    if (surface.GetType() != GeomAbs_Plane) return out;
    const gp_Ax3 ax = surface.Plane().Position();
    const gp_Pnt o = ax.Location();
    const gp_Dir n = ax.Direction();
    const gp_Dir x = ax.XDirection();
    out.found = true;
    out.origin = Vec3{o.X(), o.Y(), o.Z()};
    out.normal = Vec3{n.X(), n.Y(), n.Z()};
    out.xdir = Vec3{x.X(), x.Y(), x.Z()};
    return out;
  });
}

Found face_interior_point(const Shape& face) {
  return guarded([&] {
    Found out{};
    out.found = false;
    const TopoDS_Face f = TopoDS::Face(face.s);
    BRepTopAdaptor_FClass2d classifier(f, 1e-6);
    BRepAdaptor_Surface surface(f);
    double umin, umax, vmin, vmax;
    BRepTools::UVBounds(f, umin, umax, vmin, vmax);
    const int steps = 12;
    for (int i = 1; i < steps; ++i) {
      for (int j = 1; j < steps; ++j) {
        const double u = umin + (umax - umin) * i / steps;
        const double v = vmin + (vmax - vmin) * j / steps;
        if (classifier.Perform(gp_Pnt2d(u, v)) != TopAbs_OUT) {
          const gp_Pnt p = surface.Value(u, v);
          out.found = true;
          out.point = vec3(p.X(), p.Y(), p.Z());
          return out;
        }
      }
    }
    return out;
  });
}

// What an edge is: a line, a circle, or something else sampled into points.
EdgeInfo edge_info(const Shape& edge, double deflection, bool refine) {
  return guarded([&] {
    EdgeInfo out{};
    BRepAdaptor_Curve curve(TopoDS::Edge(edge.s));
    out.first_parameter = curve.FirstParameter();
    out.last_parameter = curve.LastParameter();
    const gp_Pnt a = curve.Value(out.first_parameter);
    const gp_Pnt b = curve.Value(out.last_parameter);
    out.first = vec3(a.X(), a.Y(), a.Z());
    out.last = vec3(b.X(), b.Y(), b.Z());
    switch (curve.GetType()) {
      case GeomAbs_Line:
        out.kind = 0;
        return out;
      case GeomAbs_Circle: {
        out.kind = 1;
        const gp_Circ circle = curve.Circle();
        const gp_Pnt c = circle.Location();
        const gp_Dir d = circle.Axis().Direction();
        out.centre = vec3(c.X(), c.Y(), c.Z());
        out.axis = vec3(d.X(), d.Y(), d.Z());
        out.radius = circle.Radius();
        break;
      }
      default:
        out.kind = 2;
    }
    GCPnts_QuasiUniformDeflection sampler(curve, deflection);
    if (sampler.IsDone() && sampler.NbPoints() >= 2) {
      for (int i = 1; i <= sampler.NbPoints(); ++i) {
        const gp_Pnt p = sampler.Value(i);
        out.samples.push_back(p.X());
        out.samples.push_back(p.Y());
        out.samples.push_back(p.Z());
      }
    }
    // The quasi-uniform sampler answers a smooth spline with its two ends, a straight chord that
    // can be far from the curve. When asked to refine, a curve that is not a line and came back as
    // two points is sampled again by the sampler that keeps the deflection.
    if (refine && out.kind == 2 && out.samples.size() <= 6) {
      GCPnts_UniformDeflection again(curve, deflection);
      if (again.IsDone() && again.NbPoints() > 2) {
        out.samples.clear();
        for (int i = 1; i <= again.NbPoints(); ++i) {
          const gp_Pnt p = again.Value(i);
          out.samples.push_back(p.X());
          out.samples.push_back(p.Y());
          out.samples.push_back(p.Z());
        }
      }
    }
    return out;
  });
}

// ----------------------------------------------- taper, sweep and loft

// Push a profile along a vector and lean the walls: the section grows by
// distance * tan(taper) on every side along the travel (a negative taper
// shrinks it). The walls are made by drafting a straight prism about the plane
// of the profile, so every wall, flat or round, leans by exactly that angle, the
// profile stays where it is, and holes close up as the material grows.
// (The old app scaled the profile about a centre it worked out wrongly; its
// walls were off for most profiles, and sometimes absurdly so.)
std::unique_ptr<Shape> extrude_tapered(const Shape& profile, double vx, double vy, double vz,
                                       double taper) {
  return guarded([&] {
    const gp_Vec travel(vx, vy, vz);
    if (travel.Magnitude() < 1e-12) fail("extrude distance is zero");
    BRepPrimAPI_MakePrism prism(profile.s, travel);
    if (!prism.IsDone()) fail("extrude failed");
    const TopoDS_Shape straight = prism.Shape();

    const gp_Dir pull(travel);
    // the profile's own plane is where the walls stay put
    GProp_GProps where;
    BRepGProp::SurfaceProperties(profile.s, where);
    const gp_Pln neutral(where.CentreOfMass(), pull);

    BRepOffsetAPI_DraftAngle drafter(straight);
    int walls = 0;
    for (TopExp_Explorer ex(straight, TopAbs_FACE); ex.More(); ex.Next()) {
      const TopoDS_Face face = TopoDS::Face(ex.Current());
      BRepAdaptor_Surface surface(face);
      if (surface.GetType() == GeomAbs_Plane) {
        // the base and the far end face along the travel: they do not lean
        if (std::abs(surface.Plane().Axis().Direction().Dot(pull)) > 1.0 - 1e-9) continue;
      }
      // OpenCASCADE's positive angle closes the section in; ours opens it out
      drafter.Add(face, pull, -taper, neutral);
      if (!drafter.AddDone()) fail("tapered extrude failed - a side of the profile cannot be tilted");
      ++walls;
    }
    if (walls == 0) fail("tapered extrude failed - the profile has no sides to tilt");
    drafter.Build();
    if (!drafter.IsDone()) fail("tapered extrude failed - the taper is too steep for this profile");
    return wrap(checked(drafter.Shape(), "Tapered extrude"));
  });
}

std::unique_ptr<Shape> sweep(const Shape& profile, const Shape& path) {
  return guarded([&] {
    if (path.s.IsNull() || path.s.ShapeType() != TopAbs_WIRE) fail("the sweep path is not a wire");
    const TopoDS_Wire spine = TopoDS::Wire(path.s);
    std::vector<TopoDS_Shape> wires;
    {
      TopTools_IndexedMapOfShape found = explore(profile.s, TopAbs_WIRE);
      for (int i = 1; i <= found.Extent(); ++i) wires.push_back(found.FindKey(i));
    }
    if (wires.empty() && profile.s.ShapeType() == TopAbs_WIRE) wires.push_back(profile.s);

    if (!wires.empty()) {
      try {
        BRepOffsetAPI_MakePipeShell shell(spine);
        shell.SetTransitionMode(BRepBuilderAPI_RightCorner);
        for (const auto& w : wires) shell.Add(TopoDS::Wire(w), false, false);
        shell.Build();
        if (shell.IsDone()) {
          if (shell.MakeSolid()) {
            TopoDS_Shape made = shell.Shape();
            if (explore(made, TopAbs_SOLID).Extent() > 0) return wrap(checked(made, "Sweep"));
          }
          TopoDS_Shape made = shell.Shape();
          if (made.ShapeType() == TopAbs_SHELL) {
            BRepBuilderAPI_MakeSolid solid(TopoDS::Shell(made));
            if (solid.IsDone()) return wrap(checked(solid.Shape(), "Sweep"));
          }
        }
      } catch (const Standard_Failure&) {
        // fall through to the plain pipe
      } catch (const std::runtime_error&) {
      }
    }

    BRepOffsetAPI_MakePipe pipe(spine, profile.s);
    pipe.Build();
    if (!pipe.IsDone()) fail("sweep failed");
    TopoDS_Shape made = pipe.Shape();
    if (explore(made, TopAbs_SOLID).Extent() == 0 && made.ShapeType() == TopAbs_SHELL) {
      try {
        BRepBuilderAPI_MakeSolid solid(TopoDS::Shell(made));
        if (solid.IsDone()) return wrap(checked(solid.Shape(), "Sweep"));
      } catch (const Standard_Failure&) {
      } catch (const std::runtime_error&) {
      }
    }
    return wrap(checked(made, "Sweep"));
  });
}

std::unique_ptr<Shape> loft(const ShapeList& profiles, bool solid, bool ruled) {
  return guarded([&] {
    if (profiles.v.size() < 2) fail("loft needs at least two profiles");
    BRepOffsetAPI_ThruSections maker(solid, ruled, 1e-6);
    for (const auto& profile : profiles.v) {
      TopTools_IndexedMapOfShape wires = explore(profile, TopAbs_WIRE);
      if (wires.Extent() == 0) fail("loft profile has no wire");
      maker.AddWire(TopoDS::Wire(wires.FindKey(1)));
    }
    maker.Build();
    if (!maker.IsDone()) fail("loft failed");
    return wrap(checked(maker.Shape(), "Loft"));
  });
}

std::unique_ptr<Shape> boolean_op(const Shape& base, const Shape& tool, std::int32_t op) {
  return guarded([&] {
    const char* names[] = {"join", "cut", "intersect"};
    if (op < 0 || op > 2) fail("unknown boolean operation");
    const std::string name = names[op];
    TopTools_ListOfShape arguments, tools;
    arguments.Append(base.s);
    tools.Append(tool.s);
    TopoDS_Shape result;
    auto run = [&](BRepAlgoAPI_BooleanOperation& algo) {
      algo.SetArguments(arguments);
      algo.SetTools(tools);
      algo.SetRunParallel(true);
      algo.SetFuzzyValue(1e-6);
      // Left to itself a boolean may rework the faces of the shapes it was
      // given, in place, and those faces are shared with earlier results.
      algo.SetNonDestructive(true);
      algo.Build();
      if (!algo.IsDone()) fail(name + " operation failed");
      result = algo.Shape();
    };
    if (op == 0) {
      BRepAlgoAPI_Fuse algo;
      run(algo);
    } else if (op == 1) {
      BRepAlgoAPI_Cut algo;
      run(algo);
    } else {
      BRepAlgoAPI_Common algo;
      run(algo);
    }
    if (!valid(result) || explore(result, TopAbs_SOLID).Extent() == 0) {
      fail(name + " removed all material");
    }
    return wrap(healed(result));
  });
}

std::unique_ptr<Shape> fuse_all(const ShapeList& shapes) {
  std::vector<TopoDS_Shape> live;
  for (const auto& s : shapes.v) {
    if (valid(s)) live.push_back(s);
  }
  if (live.empty()) return shape_null();
  if (live.size() == 1) return wrap(live[0]);
  try {
    TopTools_ListOfShape arguments, tools;
    arguments.Append(live[0]);
    for (std::size_t i = 1; i < live.size(); ++i) tools.Append(live[i]);
    BRepAlgoAPI_Fuse algo;
    algo.SetArguments(arguments);
    algo.SetTools(tools);
    algo.SetRunParallel(true);
    algo.SetFuzzyValue(1e-6);
    algo.SetNonDestructive(true);
    algo.Build();
    if (algo.IsDone() && valid(algo.Shape())) return wrap(algo.Shape());
  } catch (const Standard_Failure&) {
  }
  // pieces that cannot be fused stay side by side
  return compound_of(shapes);
}

std::unique_ptr<Shape> unify(const Shape& a) {
  const TopoDS_Shape& shape = a.s;
  if (!valid(shape)) return wrap(shape);
  const bool solid = explore(shape, TopAbs_SOLID).Extent() > 0;
  try {
    const double before = solid ? volume_of(shape) : area_of(shape);
    ShapeUpgrade_UnifySameDomain tool(shape, true, true, false);
    tool.SetSafeInputMode(true);
    tool.Build();
    TopoDS_Shape result = tool.Shape();
    if (!valid(result)) return wrap(shape);
    if (solid && explore(result, TopAbs_SOLID).Extent() == 0) return wrap(shape);
    // a unify that changed the size has done something other than tidy the
    // topology, and is not to be trusted
    const double after = solid ? volume_of(result) : area_of(result);
    if (std::abs(after - before) > std::max(1e-6, std::abs(before) * 1e-9)) return wrap(shape);
    return wrap(result);
  } catch (const Standard_Failure&) {
    return wrap(shape);
  }
}

std::unique_ptr<Shape> heal(const Shape& a) { return wrap(healed(a.s)); }

std::unique_ptr<Shape> check(const Shape& a, rust::Str what) {
  return guarded([&] { return wrap(checked(a.s, std::string(what))); });
}

double solid_volume(const Shape& a) {
  return guarded([&] { return valid(a.s) ? volume_of(a.s) : 0.0; });
}

bool is_valid_shape(const Shape& a) { return valid(a.s) && is_valid_solid(a.s); }

std::unique_ptr<Shape> fillet(const Shape& a, rust::Slice<const std::int32_t> edges, double radius) {
  return guarded([&] {
    auto picked = pick(a.s, TopAbs_EDGE, edges, "edge");
    BRepFilletAPI_MakeFillet maker(a.s);
    for (const auto& e : picked) maker.Add(radius, TopoDS::Edge(e));
    maker.Build();
    if (!maker.IsDone()) fail("fillet failed - radius " + fixed3(radius) + " is probably too large");
    return wrap(checked(maker.Shape(), "Fillet"));
  });
}

std::unique_ptr<Shape> chamfer(const Shape& a, rust::Slice<const std::int32_t> edges, double dist) {
  return guarded([&] {
    auto picked = pick(a.s, TopAbs_EDGE, edges, "edge");
    BRepFilletAPI_MakeChamfer maker(a.s);
    for (const auto& e : picked) maker.Add(dist, TopoDS::Edge(e));
    maker.Build();
    if (!maker.IsDone()) fail("chamfer failed - distance " + fixed3(dist) + " is probably too large");
    return wrap(checked(maker.Shape(), "Chamfer"));
  });
}

namespace {

// The z part of a face's outward normal where the edge meets it, middle of the edge.
double normal_z_at(const TopoDS_Face& face, const TopoDS_Edge& edge) {
  double first = 0.0, last = 0.0;
  Handle(Geom2d_Curve) pcurve = BRep_Tool::CurveOnSurface(edge, face, first, last);
  if (pcurve.IsNull()) return 0.0;
  const gp_Pnt2d uv = pcurve->Value(0.5 * (first + last));
  BRepGProp_Face props(face);
  gp_Pnt point;
  gp_Vec normal;
  props.Normal(uv.X(), uv.Y(), point, normal);
  if (normal.Magnitude() < 1e-12) return 0.0;
  return normal.Z() / normal.Magnitude();
}

// The face a chamfer measures its first distance on. Of the two faces at the edge it is the one
// whose outward normal points more upwards (larger z); when they are equally upright, the one
// with the lower index in the body's list of faces. `flip` takes the other one.
TopoDS_Face reference_face(const TopoDS_Shape& body, const TopoDS_Edge& edge, bool flip) {
  TopTools_IndexedDataMapOfShapeListOfShape ancestors;
  TopExp::MapShapesAndAncestors(body, TopAbs_EDGE, TopAbs_FACE, ancestors);
  const TopTools_IndexedMapOfShape faces = explore(body, TopAbs_FACE);
  if (!ancestors.Contains(edge)) fail("an edge does not belong to the body");
  std::vector<std::pair<int, TopoDS_Face>> found;
  for (const TopoDS_Shape& f : ancestors.FindFromKey(edge)) {
    const int index = faces.FindIndex(f);
    bool seen = false;
    for (const auto& g : found) seen = seen || g.first == index;
    if (!seen) found.emplace_back(index, TopoDS::Face(f));
  }
  if (found.empty()) fail("an edge has no face to measure on");
  std::sort(found.begin(), found.end(), [&](const auto& a, const auto& b) {
    const double za = normal_z_at(a.second, edge), zb = normal_z_at(b.second, edge);
    if (std::abs(za - zb) > 1e-9) return za > zb;
    return a.first < b.first;
  });
  const std::size_t at = (flip && found.size() > 1) ? 1 : 0;
  return found[at].second;
}

}  // namespace

// Chamfer with two distances (mode 0: `a` on the reference face, `b` on the other) or with a
// distance and an angle (mode 1: `a` along the reference face, `b` the angle in radians).
std::unique_ptr<Shape> chamfer_by(const Shape& body, rust::Slice<const std::int32_t> edges,
                                  std::int32_t mode, double a, double b, bool flip) {
  return guarded([&] {
    auto picked = pick(body.s, TopAbs_EDGE, edges, "edge");
    BRepFilletAPI_MakeChamfer maker(body.s);
    for (const auto& e : picked) {
      const TopoDS_Edge edge = TopoDS::Edge(e);
      const TopoDS_Face face = reference_face(body.s, edge, flip);
      if (mode == 0) {
        maker.Add(a, b, edge, face);
      } else {
        maker.AddDA(a, b, edge, face);
      }
    }
    maker.Build();
    if (!maker.IsDone())
      fail("chamfer failed - the distances " + fixed3(a) + " and " + fixed3(b) +
           " are probably too large");
    return wrap(checked(maker.Shape(), "Chamfer"));
  });
}

// Round edges with a radius that changes in a straight line along each edge, from `r1` at the
// end of the edge that comes first in (x, y, z) order to `r2` at the other end.
std::unique_ptr<Shape> fillet_variable(const Shape& body, rust::Slice<const std::int32_t> edges,
                                       double r1, double r2) {
  // The variable-radius fillet fails now and then when two run at the same time (it shares
  // state inside the kernel), so one runs at a time.
  static std::mutex only_one;
  const std::lock_guard<std::mutex> lock(only_one);
  return guarded([&] {
    auto picked = pick(body.s, TopAbs_EDGE, edges, "edge");
    BRepFilletAPI_MakeFillet maker(body.s);
    for (const auto& e : picked) {
      const TopoDS_Edge edge = TopoDS::Edge(e);
      BRepAdaptor_Curve curve(edge);
      const gp_Pnt p0 = curve.Value(curve.FirstParameter());
      const gp_Pnt p1 = curve.Value(curve.LastParameter());
      const double xs[3] = {p0.X() - p1.X(), p0.Y() - p1.Y(), p0.Z() - p1.Z()};
      bool later = false;  // the curve's first end comes after its last end
      for (double d : xs) {
        if (std::abs(d) > 1e-7) {
          later = d > 0;
          break;
        }
      }
      maker.Add(later ? r2 : r1, later ? r1 : r2, edge);
    }
    maker.Build();
    if (!maker.IsDone())
      fail("fillet failed - the radii " + fixed3(r1) + " and " + fixed3(r2) +
           " are probably too large");
    return wrap(checked(maker.Shape(), "Fillet"));
  });
}

// Tilt the faces by `angle` (radians) about the neutral plane: a positive angle makes the body
// narrower going along the pull direction.
std::unique_ptr<Shape> draft_faces(const Shape& body, rust::Slice<const std::int32_t> faces,
                                   double px, double py, double pz, double angle, double ox,
                                   double oy, double oz, double nx, double ny, double nz) {
  return guarded([&] {
    auto picked = pick(body.s, TopAbs_FACE, faces, "face");
    const gp_Dir pull(px, py, pz);
    const gp_Pln neutral(gp_Pnt(ox, oy, oz), gp_Dir(nx, ny, nz));
    BRepOffsetAPI_DraftAngle drafter(body.s);
    for (std::size_t i = 0; i < picked.size(); ++i) {
      const TopoDS_Face face = TopoDS::Face(picked[i]);
      BRepAdaptor_Surface surface(face);
      const std::string which = "face " + std::to_string(faces[i]);
      if (surface.GetType() == GeomAbs_Plane &&
          std::abs(surface.Plane().Axis().Direction().Dot(pull)) > 1.0 - 1e-9)
        fail(which + " is perpendicular to the pull direction, so it cannot be drafted");
      drafter.Add(face, pull, angle, neutral);
      if (!drafter.AddDone()) {
        const char* why =
            "its surface cannot be tilted about the neutral plane (it must be flat, round or "
            "conical, and must not be crossed by the plane)";
        fail(which + " cannot be drafted: " + why);
      }
    }
    drafter.Build();
    if (!drafter.IsDone())
      fail("draft failed - the angle is too large for this body, or a face cannot be tilted about the neutral plane");
    return wrap(checked(drafter.Shape(), "Draft"));
  });
}

// The outward normal of a face, at the middle of its parameter range.
Vec3 face_outward_normal(const Shape& face) {
  return guarded([&] {
    if (face.s.IsNull() || face.s.ShapeType() != TopAbs_FACE) fail("not a face");
    const TopoDS_Face f = TopoDS::Face(face.s);
    double u0, u1, v0, v1;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    BRepGProp_Face props(f);
    gp_Pnt point;
    gp_Vec normal;
    props.Normal(0.5 * (u0 + u1), 0.5 * (v0 + v1), point, normal);
    if (normal.Magnitude() < 1e-12) fail("the face has no normal");
    normal.Normalize();
    return Vec3{normal.X(), normal.Y(), normal.Z()};
  });
}

std::unique_ptr<Shape> shell(const Shape& a, rust::Slice<const std::int32_t> faces, double thickness) {
  return guarded([&] {
    auto picked = pick(a.s, TopAbs_FACE, faces, "face");
    TopTools_ListOfShape removed;
    for (const auto& f : picked) removed.Append(f);

    // OpenCASCADE's thick-solid builder is fussy: whether it succeeds depends
    // on the tolerance, on resolving self-intersections, and on the join style.
    // Work through the settings known to rescue awkward cases before giving up.
    struct Attempt {
      double tolerance;
      bool intersect;
      GeomAbs_JoinType join;
    };
    const Attempt attempts[] = {
        {1e-4, false, GeomAbs_Arc},          {1e-4, true, GeomAbs_Arc},
        {1e-3, true, GeomAbs_Arc},           {1e-3, true, GeomAbs_Intersection},
        {1e-5, true, GeomAbs_Intersection},
    };
    std::string last_error;
    for (const auto& at : attempts) {
      try {
        BRepOffsetAPI_MakeThickSolid maker;
        maker.MakeThickSolidByJoin(a.s, removed, -std::abs(thickness), at.tolerance,
                                   BRepOffset_Skin, at.intersect, false, at.join, false);
        maker.Build();
        if (!maker.IsDone()) continue;
        TopoDS_Shape result = maker.Shape();
        if (!valid(result) || explore(result, TopAbs_SOLID).Extent() == 0) continue;
        return wrap(checked(result, "Shell"));
      } catch (const Standard_Failure& e) {
        const char* text = e.GetMessageString();
        last_error = text != nullptr ? text : "";
      } catch (const std::runtime_error& e) {
        last_error = e.what();
      }
    }
    fail("shell failed - the wall is probably too thick for the smallest feature on the body" +
         (last_error.empty() ? std::string() : ": " + last_error));
  });
}

// A shell with a signed offset (negative: the wall grows inwards, positive: outwards) and,
// for some faces, a wall of their own: `special` are indices of faces, `special_offsets` their
// signed offsets. The builder tries the same settings as `shell`.
std::unique_ptr<Shape> shell_signed(const Shape& a, rust::Slice<const std::int32_t> faces,
                                    double offset, rust::Slice<const std::int32_t> special,
                                    rust::Slice<const double> special_offsets) {
  return guarded([&] {
    auto picked = pick(a.s, TopAbs_FACE, faces, "face");
    auto own = pick(a.s, TopAbs_FACE, special, "face");
    struct Attempt {
      double tolerance;
      bool intersect;
      GeomAbs_JoinType join;
    };
    const Attempt attempts[] = {
        {1e-4, true, GeomAbs_Intersection}, {1e-4, true, GeomAbs_Arc},
        {1e-3, true, GeomAbs_Intersection}, {1e-4, false, GeomAbs_Arc},
        {1e-5, true, GeomAbs_Intersection},
    };
    std::string last_error;
    for (const auto& at : attempts) {
      try {
        BRepOffset_MakeOffset maker;
        maker.Initialize(a.s, offset, at.tolerance, BRepOffset_Skin, at.intersect, false, at.join,
                         true, false);
        for (const auto& f : picked) maker.AddFace(TopoDS::Face(f));
        for (std::size_t i = 0; i < own.size(); ++i)
          maker.SetOffsetOnFace(TopoDS::Face(own[i]), special_offsets[i]);
        maker.MakeThickSolid();
        if (!maker.IsDone()) continue;
        TopoDS_Shape result = maker.Shape();
        if (!valid(result) || explore(result, TopAbs_SOLID).Extent() == 0) continue;
        return wrap(checked(result, "Shell"));
      } catch (const Standard_Failure& e) {
        const char* text = e.GetMessageString();
        last_error = text != nullptr ? text : "";
      } catch (const std::runtime_error& e) {
        last_error = e.what();
      }
    }
    fail("shell failed - the wall is probably too thick for the smallest feature on the body" +
         (last_error.empty() ? std::string() : ": " + last_error));
  });
}

// The whole body offset (negative: inwards), as a solid of its own: the other skin of a shell
// with no face open. `special` faces are offset by their own signed amounts.
std::unique_ptr<Shape> offset_solid(const Shape& a, double offset,
                                    rust::Slice<const std::int32_t> special,
                                    rust::Slice<const double> special_offsets) {
  return guarded([&] {
    auto own = pick(a.s, TopAbs_FACE, special, "face");
    const GeomAbs_JoinType joins[] = {GeomAbs_Intersection, GeomAbs_Arc};
    std::string last_error;
    for (const auto join : joins) {
      try {
        BRepOffset_MakeOffset maker;
        maker.Initialize(a.s, offset, 1e-4, BRepOffset_Skin, true, false, join, false, false);
        for (std::size_t i = 0; i < own.size(); ++i)
          maker.SetOffsetOnFace(TopoDS::Face(own[i]), special_offsets[i]);
        maker.MakeOffsetShape();
        if (!maker.IsDone()) continue;
        TopoDS_Shape result = maker.Shape();
        if (!valid(result)) continue;
        if (explore(result, TopAbs_SOLID).Extent() == 0) {
          const TopTools_IndexedMapOfShape shells = explore(result, TopAbs_SHELL);
          if (shells.Extent() != 1) continue;
          BRepBuilderAPI_MakeSolid solid(TopoDS::Shell(shells.FindKey(1)));
          if (!solid.IsDone()) continue;
          result = solid.Shape();
        }
        if (volume_of(result) < 0.0) result.Reverse();
        return wrap(checked(result, "Shell"));
      } catch (const Standard_Failure& e) {
        const char* text = e.GetMessageString();
        last_error = text != nullptr ? text : "";
      } catch (const std::runtime_error& e) {
        last_error = e.what();
      }
    }
    fail("shell failed - the wall is probably too thick for the smallest feature on the body" +
         (last_error.empty() ? std::string() : ": " + last_error));
  });
}

std::unique_ptr<Shape> compound_of(const ShapeList& shapes) {
  TopoDS_Compound comp;
  BRep_Builder builder;
  builder.MakeCompound(comp);
  for (const auto& s : shapes.v) {
    if (valid(s)) builder.Add(comp, s);
  }
  return wrap(comp);
}

std::size_t count_sub(const Shape& a, std::int32_t kind) {
  if (a.s.IsNull()) return 0;
  return static_cast<std::size_t>(a.explored(static_cast<TopAbs_ShapeEnum>(kind)).Extent());
}

std::unique_ptr<Shape> sub_shape(const Shape& a, std::int32_t kind, std::size_t index) {
  const TopTools_IndexedMapOfShape& all = a.explored(static_cast<TopAbs_ShapeEnum>(kind));
  if (index >= static_cast<std::size_t>(all.Extent())) fail("sub-shape index out of range");
  return wrap(all.FindKey(static_cast<int>(index) + 1));
}

std::unique_ptr<ShapeList> pieces(const Shape& a) {
  auto list = std::make_unique<ShapeList>();
  list->v = pieces_of(a.s);
  return list;
}

namespace {

// The box of one piece, grown by that piece's own tolerance.
// Measured from the geometry, never from a mesh: with a mesh present OpenCASCADE
// boxes the triangles instead and widens the box by their deviation, so the same
// body would report a different box before and after it was drawn.
BBox box_of_piece(const TopoDS_Shape& s) {
  Bnd_Box box;
  BRepBndLib::Add(s, box, false);
  BBox out{};
  if (box.IsVoid()) {
    out.empty = true;
    return out;
  }
  double x0, y0, z0, x1, y1, z1;
  box.Get(x0, y0, z0, x1, y1, z1);
  out.empty = false;
  out.min = vec3(x0, y0, z0);
  out.max = vec3(x1, y1, z1);
  return out;
}

}  // namespace

BBox bounding_box(const Shape& a) {
  return guarded([&] {
    // A compound of many pieces is boxed a piece at a time and the boxes are
    // joined. Boxing the whole compound at once grows every piece by the
    // largest tolerance among them, so one fuzzy piece would widen the others.
    // The old kernel did it piece by piece, and so does this.
    if (a.s.ShapeType() == TopAbs_COMPOUND) {
      auto parts = pieces_of(a.s);
      if (parts.size() > 1) {
        BBox out{};
        out.empty = true;
        for (const auto& part : parts) {
          BBox b = box_of_piece(part);
          if (b.empty) continue;
          if (out.empty) {
            out = b;
          } else {
            out.min = vec3(std::min(out.min.x, b.min.x), std::min(out.min.y, b.min.y),
                           std::min(out.min.z, b.min.z));
            out.max = vec3(std::max(out.max.x, b.max.x), std::max(out.max.y, b.max.y),
                           std::max(out.max.z, b.max.z));
          }
        }
        return out;
      }
    }
    return box_of_piece(a.s);
  });
}

Props measure(const Shape& a) {
  return guarded([&] {
    Props out{};
    const TopoDS_Shape& shape = a.s;
    // volume and first moments, a piece at a time: both add up, so the sum is
    // the whole, and it is how the old kernel measured
    double total = 0.0;
    double moment[3] = {0.0, 0.0, 0.0};
    double area = 0.0;
    for (const auto& piece : measured_pieces(shape)) {
      GProp_GProps volume;
      volume_props(piece, volume);
      const double v = volume.Mass();
      const gp_Pnt c = volume.CentreOfMass();
      total += v;
      moment[0] += v * c.X();
      moment[1] += v * c.Y();
      moment[2] += v * c.Z();
      area += area_of(piece);
    }
    if (std::abs(total) < 1e-12) {
      // nothing to weigh the centre by: a sheet, or nothing at all
      GProp_GProps props;
      BRepGProp::VolumeProperties(shape, props);
      const gp_Pnt p = props.CentreOfMass();
      out.volume = props.Mass();
      out.centre = vec3(p.X(), p.Y(), p.Z());
    } else {
      out.volume = total;
      out.centre = vec3(moment[0] / total, moment[1] / total, moment[2] / total);
    }
    out.area = area;
    out.bbox = bounding_box(a);
    out.faces = count_sub(a, TopAbs_FACE);
    out.edges = count_sub(a, TopAbs_EDGE);
    out.vertices = count_sub(a, TopAbs_VERTEX);
    out.solids = count_sub(a, TopAbs_SOLID);
    return out;
  });
}

double face_area(const Shape& a) { return guarded([&] { return area_of(a.s); }); }

double edge_length(const Shape& a) {
  return guarded([&] {
    GProp_GProps props;
    BRepGProp::LinearProperties(a.s, props);
    return props.Mass();
  });
}

Vec3 shape_centre(const Shape& a) {
  return guarded([&] {
    GProp_GProps props;
    if (a.s.ShapeType() == TopAbs_VERTEX) {
      const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(a.s));
      return vec3(p.X(), p.Y(), p.Z());
    }
    if (a.s.ShapeType() == TopAbs_EDGE) {
      BRepGProp::LinearProperties(a.s, props);
    } else {
      BRepGProp::SurfaceProperties(a.s, props);
    }
    const gp_Pnt p = props.CentreOfMass();
    return vec3(p.X(), p.Y(), p.Z());
  });
}

// ------------------------------------------------------------------ meshing

namespace {

// The quality the viewport has always asked for: a relative deviation which is
// scaled by four and by the largest side of the body, and an angle in radians.
constexpr double kDeviation = 2.0e-4;
constexpr double kAngle = 0.14;
// A mesh reporting more than this many times the wanted deviation was made for
// something else, a coarse STL export say, and is made again.
constexpr double kCoarse = 4.0;

TopoDS_Shape unplaced(const TopoDS_Shape& s) { return s.Located(TopLoc_Location()); }

bool has_faces(const TopoDS_Shape& s) { return !s.IsNull() && TopExp_Explorer(s, TopAbs_FACE).More(); }

double deflection_for(const TopoDS_Shape& shape) {
  try {
    bool any = false;
    double lo[3] = {0, 0, 0}, hi[3] = {0, 0, 0};
    for (const auto& piece : pieces_of(unplaced(shape))) {
      Bnd_Box box;
      BRepBndLib::Add(piece, box, false);
      if (box.IsVoid()) continue;
      double x0, y0, z0, x1, y1, z1;
      box.Get(x0, y0, z0, x1, y1, z1);
      const double a[3] = {x0, y0, z0}, b[3] = {x1, y1, z1};
      for (int i = 0; i < 3; ++i) {
        lo[i] = any ? std::min(lo[i], a[i]) : a[i];
        hi[i] = any ? std::max(hi[i], b[i]) : b[i];
      }
      any = true;
    }
    if (!any) return 0.1;
    const double size = std::max({hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]});
    if (!(size > 0.0)) return 0.1;
    return size * kDeviation * 4.0;
  } catch (const Standard_Failure&) {
    return 0.1;
  }
}

void run_mesher(const TopoDS_Shape& shape, double tolerance) {
  try {
    IMeshTools_Parameters p;
    p.Deflection = tolerance;
    p.Angle = kAngle;
    p.Relative = false;
    p.InParallel = g_parallel_mesh;
    p.MeshAlgo = IMeshTools_MeshAlgoType_Watson;
    BRepMesh_IncrementalMesh mesher(shape, p);
  } catch (const Standard_Failure&) {
    // a face that will not mesh stays unmeshed, whoever tries
  }
}

bool is_meshed_fine(const TopoDS_Shape& body, double wanted) {
  TopLoc_Location location;
  for (TopExp_Explorer ex(body, TopAbs_FACE); ex.More(); ex.Next()) {
    Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(TopoDS::Face(ex.Current()), location);
    if (tri.IsNull() || tri->NbTriangles() == 0 || tri->Deflection() > wanted * 1.01) return false;
  }
  return true;
}

std::size_t meshed_faces(const TopoDS_Shape& body) {
  TopLoc_Location location;
  std::size_t count = 0;
  for (TopExp_Explorer ex(body, TopAbs_FACE); ex.More(); ex.Next()) {
    Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(TopoDS::Face(ex.Current()), location);
    if (!tri.IsNull() && tri->NbTriangles() > 0) ++count;
  }
  return count;
}

}  // namespace

double mesh_deflection(const Shape& a) { return deflection_for(a.s); }

// Mesh a body for drawing, if it is not already. True when something meshed.
// The part is meshed as it was modelled, not where it was placed, so every
// copy of a part asks for the same mesh and one mesh serves them all. Faces
// that already have a fine enough mesh are left alone.
bool mesh_shape(const Shape& a, double tolerance) {
  return guarded([&] {
    if (!has_faces(a.s)) return false;
    const double wanted = tolerance > 0.0 ? tolerance : deflection_for(a.s);
    TopoDS_Shape body = unplaced(a.s);
    if (is_meshed_fine(body, wanted)) return true;

    TopLoc_Location location;
    std::vector<TopoDS_Face> todo;
    std::size_t total = 0;
    for (TopExp_Explorer ex(body, TopAbs_FACE); ex.More(); ex.Next()) {
      TopoDS_Face face = TopoDS::Face(ex.Current());
      ++total;
      Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(face, location);
      if (tri.IsNull() || tri->NbTriangles() == 0) {
        todo.push_back(face);
      } else if (tri->Deflection() > wanted * kCoarse) {
        BRepTools::Clean(face);
        todo.push_back(face);
      }
    }
    if (!todo.empty() && todo.size() < total) {
      // most of the body is meshed already: hand the mesher only the new faces
      TopoDS_Compound few;
      BRep_Builder builder;
      builder.MakeCompound(few);
      for (const auto& f : todo) builder.Add(few, f);
      run_mesher(few, wanted);
    } else if (!todo.empty()) {
      run_mesher(body, wanted);
    }
    return meshed_faces(body) > 0;
  });
}

FaceMesh face_mesh(const Shape& a, std::size_t index) {
  return guarded([&] {
    const TopTools_IndexedMapOfShape& all = a.explored(TopAbs_FACE);
    if (index >= static_cast<std::size_t>(all.Extent())) fail("face index out of range");
    const TopoDS_Face face = TopoDS::Face(all.FindKey(static_cast<int>(index) + 1));
    FaceMesh out;
    out.meshed = false;
    out.deflection = 0.0;
    TopLoc_Location location;
    Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(face, location);
    if (tri.IsNull() || tri->NbTriangles() == 0) return out;
    if (!tri->HasNormals()) tri->ComputeNormals();
    const gp_Trsf trsf = location.Transformation();
    const bool reversed = face.Orientation() == TopAbs_REVERSED;
    out.meshed = true;
    out.deflection = tri->Deflection();
    for (int i = 1; i <= tri->NbNodes(); ++i) {
      const gp_Pnt p = tri->Node(i).Transformed(trsf);
      out.positions.push_back(p.X());
      out.positions.push_back(p.Y());
      out.positions.push_back(p.Z());
      gp_Dir n = tri->Normal(i).Transformed(trsf);
      if (reversed) n.Reverse();
      out.normals.push_back(n.X());
      out.normals.push_back(n.Y());
      out.normals.push_back(n.Z());
    }
    for (int i = 1; i <= tri->NbTriangles(); ++i) {
      int n1, n2, n3;
      tri->Triangle(i).Get(n1, n2, n3);
      if (reversed) std::swap(n2, n3);
      out.indices.push_back(static_cast<std::uint32_t>(n1 - 1));
      out.indices.push_back(static_cast<std::uint32_t>(n2 - 1));
      out.indices.push_back(static_cast<std::uint32_t>(n3 - 1));
    }
    return out;
  });
}

rust::Vec<double> edge_polyline(const Shape& a, std::size_t index, double deflection) {
  return guarded([&] {
    const TopTools_IndexedMapOfShape& all = a.explored(TopAbs_EDGE);
    if (index >= static_cast<std::size_t>(all.Extent())) fail("edge index out of range");
    const TopoDS_Edge edge = TopoDS::Edge(all.FindKey(static_cast<int>(index) + 1));
    rust::Vec<double> out;
    if (BRep_Tool::Degenerated(edge)) return out;
    BRepAdaptor_Curve curve(edge);
    GCPnts_TangentialDeflection points(curve, kAngle, deflection > 0.0 ? deflection : 0.1);
    for (int i = 1; i <= points.NbPoints(); ++i) {
      const gp_Pnt p = points.Value(i);
      out.push_back(p.X());
      out.push_back(p.Y());
      out.push_back(p.Z());
    }
    return out;
  });
}

// -------------------------------------------------------------------- files

std::unique_ptr<Shape> read_step(rust::Str path) {
  return guarded([&] {
    STEPControl_Reader reader;
    if (reader.ReadFile(std::string(path).c_str()) != IFSelect_RetDone) fail("could not read STEP file");
    reader.TransferRoots();
    std::vector<TopoDS_Shape> shapes;
    for (int i = 1; i <= reader.NbShapes(); ++i) {
      TopoDS_Shape s = reader.Shape(i);
      if (valid(s)) shapes.push_back(s);
    }
    if (shapes.empty()) fail("STEP file contained no geometry");
    if (shapes.size() == 1) return wrap(shapes[0]);
    ShapeList list;
    list.v = shapes;
    return compound_of(list);
  });
}

std::unique_ptr<Shape> read_iges(rust::Str path) {
  return guarded([&] {
    IGESControl_Controller::Init();
    IGESControl_Reader reader;
    if (reader.ReadFile(std::string(path).c_str()) != IFSelect_RetDone) fail("could not read IGES file");
    reader.TransferRoots();
    TopoDS_Shape shape = reader.OneShape();
    if (!valid(shape)) fail("IGES file contained no geometry");
    return wrap(shape);
  });
}

std::unique_ptr<Shape> read_brep_file(rust::Str path) {
  return guarded([&] {
    TopoDS_Shape shape;
    BRep_Builder builder;
    if (!BRepTools::Read(shape, std::string(path).c_str(), builder)) fail("could not read BREP file");
    return wrap(shape);
  });
}

void write_step(const Shape& a, rust::Str path) {
  guarded([&] {
    STEPControl_Writer writer;
    Interface_Static::SetCVal("write.step.schema", "AP214IS");
    Interface_Static::SetCVal("write.step.unit", "MM");
    if (writer.Transfer(a.s, STEPControl_AsIs) != IFSelect_RetDone) fail("STEP transfer failed");
    if (writer.Write(std::string(path).c_str()) != IFSelect_RetDone) fail("could not write STEP file");
    return 0;
  });
}

void write_iges(const Shape& a, rust::Str path) {
  guarded([&] {
    IGESControl_Controller::Init();
    IGESControl_Writer writer("MM", 0);
    writer.AddShape(a.s);
    writer.ComputeModel();
    if (!writer.Write(std::string(path).c_str())) fail("could not write IGES file");
    return 0;
  });
}

void write_stl(const Shape& a, rust::Str path, double deflection, double angular, bool ascii) {
  guarded([&] {
    BRepMesh_IncrementalMesh(a.s, deflection, false, angular, true);
    StlAPI_Writer writer;
    writer.ASCIIMode() = ascii;
    if (!writer.Write(a.s, std::string(path).c_str())) fail("could not write STL file");
    return 0;
  });
}

void write_brep_file(const Shape& a, rust::Str path) {
  guarded([&] {
    if (!BRepTools::Write(a.s, std::string(path).c_str())) fail("could not write BREP file");
    return 0;
  });
}

rust::String write_brep(const Shape& a) {
  return guarded([&] {
    if (a.s.IsNull()) fail("there is no shape to write");
    std::ostringstream out;
    BRepTools::Write(a.s, out);
    return rust::String(out.str());
  });
}

std::unique_ptr<Shape> read_brep(rust::Str text) {
  return guarded([&] {
    std::istringstream in(std::string(text.data(), text.size()));
    TopoDS_Shape shape;
    BRep_Builder builder;
    BRepTools::Read(shape, in, builder);
    if (shape.IsNull()) fail("the BREP text holds no shape");
    return wrap(shape);
  });
}

}  // namespace sf

// ------------------------------------------------------------ face parameters
// Added for the sculpt skin on a B-rep body: where a place (u, v) of a face is, which way is out
// there, how a point projects onto the face, and the triangulation with its parameters.

#include <BRepExtrema_SupportType.hxx>
#include <Geom_Surface.hxx>
#include <ShapeAnalysis_Surface.hxx>
#include <Poly_Triangulation.hxx>

namespace sf {

// [umin, umax, vmin, vmax] of the face's trimmed area.
rust::Vec<double> face_uv_bounds(const Shape& face) {
  return guarded([&] {
    if (face.s.IsNull() || face.s.ShapeType() != TopAbs_FACE) fail("not a face");
    double u0, u1, v0, v1;
    BRepTools::UVBounds(TopoDS::Face(face.s), u0, u1, v0, v1);
    rust::Vec<double> out;
    for (double d : {u0, u1, v0, v1}) out.push_back(d);
    return out;
  });
}

// [px py pz, dPdu xyz, dPdv xyz, outward unit normal xyz, singular (0 or 1)] at (u, v). At a
// singular place (a pole, a cone tip) the normal is taken a little way towards the middle of
// the face.
rust::Vec<double> face_eval(const Shape& face, double u, double v) {
  return guarded([&] {
    if (face.s.IsNull() || face.s.ShapeType() != TopAbs_FACE) fail("not a face");
    const TopoDS_Face f = TopoDS::Face(face.s);
    const BRepAdaptor_Surface surface(f);
    gp_Pnt p;
    gp_Vec du, dv;
    surface.D1(u, v, p, du, dv);
    gp_Vec n = du.Crossed(dv);
    bool singular = false;
    const double scale = std::max(du.Magnitude() * dv.Magnitude(), 1e-300);
    const double shortest = std::min(du.Magnitude(), dv.Magnitude());
    const double longest = std::max(du.Magnitude(), dv.Magnitude());
    if (n.Magnitude() < 1e-9 * scale || shortest < 1e-9 * longest || n.Magnitude() < 1e-300) {
      singular = true;
      double u0, u1, v0, v1;
      BRepTools::UVBounds(f, u0, u1, v0, v1);
      const double k = 1e-6;
      const double us = u + k * ((u0 + u1) / 2.0 - u);
      const double vs = v + k * ((v0 + v1) / 2.0 - v);
      gp_Pnt p2;
      gp_Vec du2, dv2;
      surface.D1(us, vs, p2, du2, dv2);
      n = du2.Crossed(dv2);
    }
    if (n.Magnitude() > 0.0) n.Normalize();
    if (f.Orientation() == TopAbs_REVERSED) n.Reverse();
    rust::Vec<double> out;
    for (double d : {p.X(), p.Y(), p.Z(), du.X(), du.Y(), du.Z(), dv.X(), dv.Y(), dv.Z(), n.X(),
                     n.Y(), n.Z(), singular ? 1.0 : 0.0})
      out.push_back(d);
    return out;
  });
}

// [u, v, distance, qx, qy, qz]: the nearest place of the face (trimmed) to a point.
rust::Vec<double> face_project(const Shape& face, double x, double y, double z) {
  return guarded([&] {
    if (face.s.IsNull() || face.s.ShapeType() != TopAbs_FACE) fail("not a face");
    const TopoDS_Face f = TopoDS::Face(face.s);
    const TopoDS_Vertex vert = BRepBuilderAPI_MakeVertex(gp_Pnt(x, y, z));
    BRepExtrema_DistShapeShape dist(vert, f);
    if (!dist.IsDone() || dist.NbSolution() < 1) fail("could not project the point onto the face");
    const gp_Pnt q = dist.PointOnShape2(1);
    double u = 0.0, v = 0.0;
    bool have = false;
    if (dist.SupportTypeShape2(1) == BRepExtrema_IsInFace) {
      dist.ParOnFaceS2(1, u, v);
      have = true;
    }
    double u0, u1, v0, v1;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    if (!have) {
      const Handle(Geom_Surface) s = BRep_Tool::Surface(f);
      ShapeAnalysis_Surface analysis(s);
      const gp_Pnt2d uv = analysis.ValueOfUV(q, 1e-9);
      u = uv.X();
      v = uv.Y();
    }
    BRepAdaptor_Surface surface(f);
    if (surface.IsUPeriodic()) {
      const double period = surface.UPeriod();
      while (u < u0 - 1e-9) u += period;
      while (u > u1 + 1e-9) u -= period;
    }
    if (surface.IsVPeriodic()) {
      const double period = surface.VPeriod();
      while (v < v0 - 1e-9) v += period;
      while (v > v1 + 1e-9) v -= period;
    }
    rust::Vec<double> out;
    for (double d : {u, v, dist.Value(), q.X(), q.Y(), q.Z()}) out.push_back(d);
    return out;
  });
}

// The nodes of the face's triangulation: x y z u v for each. Empty when the face is not meshed.
rust::Vec<double> face_uv_nodes(const Shape& a, std::size_t index) {
  return guarded([&] {
    const TopTools_IndexedMapOfShape& all = a.explored(TopAbs_FACE);
    if (index >= static_cast<std::size_t>(all.Extent())) fail("face index out of range");
    const TopoDS_Face face = TopoDS::Face(all.FindKey(static_cast<int>(index) + 1));
    rust::Vec<double> out;
    TopLoc_Location location;
    Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(face, location);
    if (tri.IsNull() || tri->NbTriangles() == 0 || !tri->HasUVNodes()) return out;
    const gp_Trsf trsf = location.Transformation();
    for (int i = 1; i <= tri->NbNodes(); ++i) {
      const gp_Pnt p = tri->Node(i).Transformed(trsf);
      const gp_Pnt2d uv = tri->UVNode(i);
      for (double d : {p.X(), p.Y(), p.Z(), uv.X(), uv.Y()}) out.push_back(d);
    }
    return out;
  });
}

// The triangles of that triangulation over the node numbers (counted from zero), wound outwards.
rust::Vec<std::uint32_t> face_uv_triangles(const Shape& a, std::size_t index) {
  return guarded([&] {
    const TopTools_IndexedMapOfShape& all = a.explored(TopAbs_FACE);
    if (index >= static_cast<std::size_t>(all.Extent())) fail("face index out of range");
    const TopoDS_Face face = TopoDS::Face(all.FindKey(static_cast<int>(index) + 1));
    rust::Vec<std::uint32_t> out;
    TopLoc_Location location;
    Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(face, location);
    if (tri.IsNull() || tri->NbTriangles() == 0 || !tri->HasUVNodes()) return out;
    const bool reversed = face.Orientation() == TopAbs_REVERSED;
    for (int i = 1; i <= tri->NbTriangles(); ++i) {
      int n1, n2, n3;
      tri->Triangle(i).Get(n1, n2, n3);
      if (reversed) std::swap(n2, n3);
      out.push_back(static_cast<std::uint32_t>(n1 - 1));
      out.push_back(static_cast<std::uint32_t>(n2 - 1));
      out.push_back(static_cast<std::uint32_t>(n3 - 1));
    }
    return out;
  });
}

}  // namespace sf

// ------------------------------------------------------------ face parameters, many at once
// The same answers as face_eval, face_project and face_contains, for many places of one face in
// one call: what does not depend on the place (the face's surface, its parameter box, its
// classifier) is made once. For the skin of a sculpt on a body, which asks this of every one of
// its points.

namespace sf {

namespace {

// Whether a surface's own evaluation can be shared between places without changing a bit of the
// answer: the elementary surfaces (their formulas have no cached spans, unlike a B-spline).
bool shareable(GeomAbs_SurfaceType t) {
  return t == GeomAbs_Plane || t == GeomAbs_Cylinder || t == GeomAbs_Cone || t == GeomAbs_Sphere ||
         t == GeomAbs_Torus;
}

// face_eval's numbers at (u, v) on an adaptor of the face.
void eval_into(const TopoDS_Face& f, const BRepAdaptor_Surface& surface, double u, double v,
               rust::Vec<double>& out) {
  gp_Pnt p;
  gp_Vec du, dv;
  surface.D1(u, v, p, du, dv);
  gp_Vec n = du.Crossed(dv);
  bool singular = false;
  const double scale = std::max(du.Magnitude() * dv.Magnitude(), 1e-300);
  const double shortest = std::min(du.Magnitude(), dv.Magnitude());
  const double longest = std::max(du.Magnitude(), dv.Magnitude());
  if (n.Magnitude() < 1e-9 * scale || shortest < 1e-9 * longest || n.Magnitude() < 1e-300) {
    singular = true;
    double u0, u1, v0, v1;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    const double k = 1e-6;
    const double us = u + k * ((u0 + u1) / 2.0 - u);
    const double vs = v + k * ((v0 + v1) / 2.0 - v);
    gp_Pnt p2;
    gp_Vec du2, dv2;
    surface.D1(us, vs, p2, du2, dv2);
    n = du2.Crossed(dv2);
  }
  if (n.Magnitude() > 0.0) n.Normalize();
  if (f.Orientation() == TopAbs_REVERSED) n.Reverse();
  for (double d : {p.X(), p.Y(), p.Z(), du.X(), du.Y(), du.Z(), dv.X(), dv.Y(), dv.Z(), n.X(), n.Y(),
                   n.Z(), singular ? 1.0 : 0.0})
    out.push_back(d);
}

}  // namespace

// face_eval at many places (u v pairs): 13 numbers each, in order.
rust::Vec<double> face_eval_many(const Shape& face, rust::Slice<const double> uv) {
  return guarded([&] {
    if (face.s.IsNull() || face.s.ShapeType() != TopAbs_FACE) fail("not a face");
    const TopoDS_Face f = TopoDS::Face(face.s);
    rust::Vec<double> out;
    out.reserve(uv.size() / 2 * 13);
    const BRepAdaptor_Surface shared(f);
    const bool share = shareable(shared.GetType());
    for (std::size_t k = 0; k + 1 < uv.size(); k += 2) {
      if (share) {
        eval_into(f, shared, uv[k], uv[k + 1], out);
      } else {
        // a surface with cached spans is looked at afresh for every place, as face_eval does
        const BRepAdaptor_Surface surface(f);
        eval_into(f, surface, uv[k], uv[k + 1], out);
      }
    }
    return out;
  });
}

// face_project for many points (x y z each): 6 numbers each (u, v, distance, the point), or six
// NaNs for a point that could not be projected.
rust::Vec<double> face_project_many(const Shape& face, rust::Slice<const double> xyz) {
  return guarded([&] {
    if (face.s.IsNull() || face.s.ShapeType() != TopAbs_FACE) fail("not a face");
    const TopoDS_Face f = TopoDS::Face(face.s);
    double u0, u1, v0, v1;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    const BRepAdaptor_Surface surface(f);
    rust::Vec<double> out;
    out.reserve(xyz.size() / 3 * 6);
    const double nan = std::numeric_limits<double>::quiet_NaN();
    for (std::size_t k = 0; k + 2 < xyz.size(); k += 3) {
      const TopoDS_Vertex vert = BRepBuilderAPI_MakeVertex(gp_Pnt(xyz[k], xyz[k + 1], xyz[k + 2]));
      BRepExtrema_DistShapeShape dist(vert, f);
      if (!dist.IsDone() || dist.NbSolution() < 1) {
        for (int i = 0; i < 6; ++i) out.push_back(nan);
        continue;
      }
      const gp_Pnt q = dist.PointOnShape2(1);
      double u = 0.0, v = 0.0;
      bool have = false;
      if (dist.SupportTypeShape2(1) == BRepExtrema_IsInFace) {
        dist.ParOnFaceS2(1, u, v);
        have = true;
      }
      if (!have) {
        const Handle(Geom_Surface) s = BRep_Tool::Surface(f);
        ShapeAnalysis_Surface analysis(s);
        const gp_Pnt2d p = analysis.ValueOfUV(q, 1e-9);
        u = p.X();
        v = p.Y();
      }
      if (surface.IsUPeriodic()) {
        const double period = surface.UPeriod();
        while (u < u0 - 1e-9) u += period;
        while (u > u1 + 1e-9) u -= period;
      }
      if (surface.IsVPeriodic()) {
        const double period = surface.VPeriod();
        while (v < v0 - 1e-9) v += period;
        while (v > v1 + 1e-9) v -= period;
      }
      for (double d : {u, v, dist.Value(), q.X(), q.Y(), q.Z()}) out.push_back(d);
    }
    return out;
  });
}

// face_contains for many points (x y z each) of a planar face: 1 inside or on, 0 outside.
rust::Vec<std::uint8_t> face_contains_many(const Shape& face, rust::Slice<const double> xyz) {
  return guarded([&] {
    const TopoDS_Face f = TopoDS::Face(face.s);
    BRepTopAdaptor_FClass2d classifier(f, 1e-6);
    BRepAdaptor_Surface surface(f);
    const gp_Pln plane = surface.Plane();
    rust::Vec<std::uint8_t> out;
    out.reserve(xyz.size() / 3);
    for (std::size_t k = 0; k + 2 < xyz.size(); k += 3) {
      double u = 0.0, v = 0.0;
      ElSLib::Parameters(plane, pnt(xyz[k], xyz[k + 1], xyz[k + 2]), u, v);
      out.push_back(classifier.Perform(gp_Pnt2d(u, v)) != TopAbs_OUT ? 1 : 0);
    }
    return out;
  });
}

// For many places (u v pairs) of a face: 1 where the place is inside the face's trimmed area (not
// on its boundary and not outside it), by the face's own classifier.
rust::Vec<std::uint8_t> face_inside_uv_many(const Shape& face, rust::Slice<const double> uv) {
  return guarded([&] {
    if (face.s.IsNull() || face.s.ShapeType() != TopAbs_FACE) fail("not a face");
    const TopoDS_Face f = TopoDS::Face(face.s);
    BRepTopAdaptor_FClass2d classifier(f, 1e-6);
    rust::Vec<std::uint8_t> out;
    out.reserve(uv.size() / 2);
    for (std::size_t k = 0; k + 1 < uv.size(); k += 2)
      out.push_back(classifier.Perform(gp_Pnt2d(uv[k], uv[k + 1])) == TopAbs_IN ? 1 : 0);
    return out;
  });
}

}  // namespace sf
