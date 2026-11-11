// Sweeps and lofts with more control (Wave 1, kernel geometry gaps): a point at a share of an
// edge's length, a loft through sections with continuity and smoothing (and closed round on itself),
// and a sweep of sections guided by one or two rails.
//
// The loft is OpenCASCADE's skinning (BRepOffsetAPI_ThruSections): the surface passes through every
// section; between them it is a B-spline of the chosen continuity. There are no end conditions
// (tangency to a neighbouring face at the first or last section): the kernel's skinning has no
// such input in 7.9.3.
//
// The rail sweep is BRepOffsetAPI_MakePipeShell along the first rail with every section added at its
// own place (not moved onto the rail), so between two sections the shape is interpolated in the
// moving frame of the rail: a section point that lies on the rail stays on it. With a second rail
// the frame turns so that it points at the second rail (the same share of its length) and the
// section is scaled so that it keeps touching it (contact on the border).

#include "sf-kernel/cpp/shim.h"
#include "sf-kernel/src/ffi.rs.h"

#include <cmath>
#include <stdexcept>
#include <string>
#include <vector>

#include <BRepAdaptor_Curve.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <BRepBndLib.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <GProp_GProps.hxx>
#include <Standard_Failure.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Wire.hxx>

namespace sf {

namespace {

[[noreturn]] void fail(const std::string& message) { throw std::runtime_error(message); }

template <typename F>
auto guard(const char* what, F&& f) -> decltype(f()) {
  try {
    return f();
  } catch (const Standard_Failure& e) {
    const char* text = e.GetMessageString();
    fail(std::string(what) + " failed in the kernel" +
         (text != nullptr && *text != '\0' ? std::string(": ") + text : std::string()));
  }
}

std::unique_ptr<Shape> wrapped(const TopoDS_Shape& s) { return std::make_unique<Shape>(s); }

double volume_of(const TopoDS_Shape& s) {
  GProp_GProps props;
  BRepGProp::VolumeProperties(s, props);
  return props.Mass();
}

double size_of(const TopoDS_Shape& s) {
  Bnd_Box box;
  BRepBndLib::Add(s, box);
  if (box.IsVoid()) return 1.0;
  double x0, y0, z0, x1, y1, z1;
  box.Get(x0, y0, z0, x1, y1, z1);
  return std::max({x1 - x0, y1 - y0, z1 - z0, 1.0});
}

TopoDS_Wire first_wire(const TopoDS_Shape& s, const char* what, std::size_t k) {
  if (s.IsNull()) fail(std::string(what) + " " + std::to_string(k + 1) + " is empty");
  if (s.ShapeType() == TopAbs_WIRE) return TopoDS::Wire(s);
  TopTools_IndexedMapOfShape wires;
  TopExp::MapShapes(s, TopAbs_WIRE, wires);
  if (wires.Extent() == 0) fail(std::string(what) + " " + std::to_string(k + 1) + " has no outline");
  return TopoDS::Wire(wires.FindKey(1));
}

double gap(const TopoDS_Shape& a, const TopoDS_Shape& b) {
  BRepExtrema_DistShapeShape d(a, b);
  if (!d.IsDone()) return 1e300;
  return d.Value();
}

// A valid solid (or, when `solid` is false, a valid shape) with some volume, or a message.
TopoDS_Shape must_be_good(const TopoDS_Shape& s, bool solid, const char* what) {
  if (s.IsNull()) fail(std::string(what) + " made nothing");
  BRepCheck_Analyzer check(s);
  if (!check.IsValid())
    fail(std::string(what) + " made a shape that is not valid (its faces cross or do not join)");
  if (solid) {
    if (TopExp_Explorer(s, TopAbs_SOLID).More() == false) fail(std::string(what) + " did not make a solid");
    if (!(std::abs(volume_of(s)) > 1e-12)) fail(std::string(what) + " made a solid with no volume");
  }
  return s;
}

}  // namespace

EdgeStart edge_point_at(const Shape& edge, double fraction) {
  return guard("Point on edge", [&] {
    EdgeStart out{};
    if (edge.s.IsNull() || edge.s.ShapeType() != TopAbs_EDGE) return out;
    const BRepAdaptor_Curve curve(TopoDS::Edge(edge.s));
    const double t0 = curve.FirstParameter(), t1 = curve.LastParameter();
    const double length = GCPnts_AbscissaPoint::Length(curve);
    double t = t0;
    const double f = std::min(1.0, std::max(0.0, fraction));
    if (f >= 1.0) {
      t = t1;
    } else if (f > 0.0 && length > 0.0) {
      GCPnts_AbscissaPoint at(curve, f * length, t0);
      if (!at.IsDone()) return out;
      t = at.Parameter();
    }
    gp_Pnt p;
    gp_Vec d;
    curve.D1(t, p, d);
    if (d.Magnitude() < 1e-15) return out;
    d.Normalize();
    out.found = true;
    out.point = Vec3{p.X(), p.Y(), p.Z()};
    out.tangent = Vec3{d.X(), d.Y(), d.Z()};
    return out;
  });
}

std::unique_ptr<Shape> loft_ex(const ShapeList& profiles, bool solid, bool ruled, bool closed,
                               std::int32_t continuity, bool smoothing) {
  return guard("Loft", [&] {
    if (profiles.v.size() < 2) fail("a loft needs at least two sections");
    if (closed && profiles.v.size() < 3) fail("a loft that closes round on itself needs at least three sections");
    BRepOffsetAPI_ThruSections maker(solid, ruled, 1e-6);
    std::vector<TopoDS_Wire> wires;
    for (std::size_t k = 0; k < profiles.v.size(); ++k) wires.push_back(first_wire(profiles.v[k], "section", k));
    for (const auto& w : wires) maker.AddWire(w);
    // the same wire again at the end: the skin closes round on itself
    if (closed) maker.AddWire(wires.front());
    if (!ruled) {
      GeomAbs_Shape c = GeomAbs_C2;
      if (continuity <= 0) c = GeomAbs_C0;
      else if (continuity == 1) c = GeomAbs_C1;
      maker.SetContinuity(c);
      maker.SetSmoothing(smoothing);
    }
    maker.CheckCompatibility(true);
    maker.Build();
    if (!maker.IsDone())
      fail("the sections could not be joined; check that each is one closed outline and that they do not cross");
    return wrapped(must_be_good(maker.Shape(), solid, "The loft"));
  });
}

std::unique_ptr<Shape> rail_sweep(const ShapeList& profiles, const Shape& rail1, const Shape& rail2,
                                  bool solid) {
  return guard("Loft with rails", [&] {
    if (profiles.v.size() < 2) fail("a loft with rails needs at least two sections");
    if (rail1.s.IsNull() || rail1.s.ShapeType() != TopAbs_WIRE) fail("the first rail is not a curve");
    const TopoDS_Wire spine = TopoDS::Wire(rail1.s);
    const bool two = !rail2.s.IsNull();
    if (two && rail2.s.ShapeType() != TopAbs_WIRE) fail("the second rail is not a curve");
    std::vector<TopoDS_Wire> wires;
    for (std::size_t k = 0; k < profiles.v.size(); ++k) wires.push_back(first_wire(profiles.v[k], "section", k));
    double size = size_of(spine);
    for (const auto& w : wires) size = std::max(size, size_of(w));
    const double tol = 1e-4 * size;
    // every section must touch every rail, and each rail runs from the first section to the last
    auto check_rail = [&](const TopoDS_Wire& rail, const char* name) {
      for (std::size_t k = 0; k < wires.size(); ++k) {
        if (gap(rail, wires[k]) > tol)
          fail(std::string(name) + " does not pass through section " + std::to_string(k + 1) +
               "; draw the rail so that it touches the outline of every section");
      }
      TopoDS_Vertex a, b;
      TopExp::Vertices(rail, a, b);
      if (a.IsNull() || b.IsNull()) fail(std::string(name) + " has no ends");
      const bool forward = gap(a, wires.front()) <= tol && gap(b, wires.back()) <= tol;
      const bool backward = gap(b, wires.front()) <= tol && gap(a, wires.back()) <= tol;
      if (!forward && !backward)
        fail(std::string(name) + " must start on the first section and end on the last one");
    };
    check_rail(spine, "The first rail");
    if (two) check_rail(TopoDS::Wire(rail2.s), "The second rail");
    BRepOffsetAPI_MakePipeShell shell(spine);
    if (two) {
      shell.SetMode(TopoDS::Wire(rail2.s), true, BRepFill_ContactOnBorder);
    } else {
      shell.SetMode(false);
    }
    for (const auto& w : wires) shell.Add(w, false, false);
    // a tighter approximation than the default (1e-4) keeps the skin on the second rail
    shell.SetTolerance(1e-6, 1e-6, 1e-4);
    shell.SetMaxSegments(200);
    shell.Build();
    if (!shell.IsDone())
      fail("the sections could not be swept along the rails; check that the sections have the same number of sides and that the rails do not cross the sections twice");
    if (solid && !shell.MakeSolid()) fail("the loft along the rails could not be closed into a solid");
    TopoDS_Shape out = shell.Shape();
    must_be_good(out, solid, "The loft along the rails");
    if (solid && volume_of(out) < 0.0) out.Reverse();
    return wrapped(out);
  });
}

}  // namespace sf
