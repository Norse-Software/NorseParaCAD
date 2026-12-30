// Wrapping a flat profile round a cylinder (Wave 2, agent 2.3). See shim.h.
//
// A face that lies in a plane parallel to a cylinder's axis is rolled onto the cylinder without
// stretching: a point of the plane at distance u (measured square to the axis, from the line where
// the plane would touch the cylinder) and v (along the axis) goes to the point of the cylinder at
// the angle u / R and the height v. So the length of a curve across the axis becomes the same
// length of arc, and the area of the face stays the same.
//
// The cylinder's parameters are that angle and that height, so the map is a straight (affine) one
// from the plane to the cylinder's parameter plane. Each edge of the face is turned into a B-spline
// (exact for lines, arcs and splines alike), its poles are carried over by that map (an affine map
// of the poles of a B-spline, rational or not, maps the curve exactly), and the result is the curve
// of the edge on the cylinder's surface. The seam of the cylinder is put opposite the touching
// line, so a profile less than a full turn wide never crosses it.

#include "sf-kernel/cpp/shim.h"
#include "sf-kernel/src/ffi.rs.h"

#include <cmath>
#include <stdexcept>
#include <string>

#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepGProp.hxx>
#include <BRepLib.hxx>
#include <GProp_GProps.hxx>
#include <algorithm>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Tool.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <GeomConvert.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <ShapeAnalysis.hxx>
#include <ShapeFix_Shape.hxx>
#include <vector>
#include <Standard_Failure.hxx>
#include <TColStd_Array1OfInteger.hxx>
#include <TColStd_Array1OfReal.hxx>
#include <TColgp_Array1OfPnt2d.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Ax3.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Vec.hxx>

namespace sf {

namespace {

[[noreturn]] void fail(const std::string& message) { throw std::runtime_error(message); }

struct Roll {
  gp_Pnt origin;  // a point of the axis
  gp_Vec axis;    // along the axis, unit
  gp_Vec across;  // square to the axis in the plane, unit: the way u grows
  double radius;

  gp_Pnt2d map(const gp_Pnt& p) const {
    const gp_Vec d(origin, p);
    const double u = d.Dot(across);
    if (std::abs(u) >= M_PI * radius * (1.0 - 1e-9)) {
      fail("the profile reaches round to the back of the cylinder: it must be less than a turn "
           "wide, " + std::to_string(2.0 * M_PI * radius) + " mm here, and lie within half a turn "
           "each way of the line where the sketch plane faces the cylinder");
    }
    // the seam is opposite the touching line, which is at the angle pi
    return gp_Pnt2d(M_PI + u / radius, d.Dot(axis));
  }
};

double area_of(const TopoDS_Shape& face) {
  GProp_GProps props;
  // adaptive, to a relative error of 1e-9: the fixed rule is off by a part in a thousand for a
  // face on a cylinder bounded by B-splines
  BRepGProp::SurfaceProperties(face, props, 1e-9);
  return props.Mass();
}

TopoDS_Edge rolled_edge(const TopoDS_Edge& edge, const Handle(Geom_Surface)& surface,
                        const Roll& roll) {
  double first = 0.0, last = 0.0;
  const Handle(Geom_Curve) curve = BRep_Tool::Curve(edge, first, last);
  if (curve.IsNull()) fail("an edge of the profile has no curve");
  Handle(Geom_BSplineCurve) b =
      GeomConvert::CurveToBSplineCurve(new Geom_TrimmedCurve(curve, first, last));
  if (b.IsNull()) fail("an edge of the profile cannot be turned into a B-spline");
  if (b->IsPeriodic()) {
    b = Handle(Geom_BSplineCurve)::DownCast(b->Copy());
    b->SetNotPeriodic();
  }
  const int n = b->NbPoles();
  TColgp_Array1OfPnt2d poles(1, n);
  for (int i = 1; i <= n; ++i) poles(i) = roll.map(b->Pole(i));
  TColStd_Array1OfReal knots(1, b->NbKnots());
  b->Knots(knots);
  TColStd_Array1OfInteger mults(1, b->NbKnots());
  b->Multiplicities(mults);
  Handle(Geom2d_BSplineCurve) c2;
  if (b->IsRational()) {
    TColStd_Array1OfReal weights(1, n);
    b->Weights(weights);
    c2 = new Geom2d_BSplineCurve(poles, weights, knots, mults, b->Degree());
  } else {
    c2 = new Geom2d_BSplineCurve(poles, knots, mults, b->Degree());
  }
  BRepBuilderAPI_MakeEdge made(c2, surface, c2->FirstParameter(), c2->LastParameter());
  if (!made.IsDone()) fail("an edge of the profile cannot be laid on the cylinder");
  TopoDS_Edge out = made.Edge();
  BRepLib::BuildCurves3d(out);
  out.Orientation(edge.Orientation());
  return out;
}

TopoDS_Wire rolled_wire(const TopoDS_Wire& wire, const TopoDS_Face& face,
                        const Handle(Geom_Surface)& surface, const Roll& roll, bool reverse) {
  BRepBuilderAPI_MakeWire made;
  for (BRepTools_WireExplorer e(wire, face); e.More(); e.Next()) {
    made.Add(rolled_edge(e.Current(), surface, roll));
    if (!made.IsDone()) fail("the edges of the profile do not join up once laid on the cylinder");
  }
  TopoDS_Wire out = made.Wire();
  // the explorer walks the edges the way the face sees them, so the new wire runs the same way
  // round; `reverse` turns it when the profile's face looks away from the cylinder's outside
  if (reverse) out.Reverse();
  return out;
}

}  // namespace

std::unique_ptr<Shape> wrap_on_cylinder(const Shape& face, rust::Slice<const double> frame,
                                        double radius, bool reverse) {
  try {
    if (frame.size() != 9) fail("the frame of the cylinder needs nine numbers");
    if (!(radius > 0.0)) fail("the cylinder's radius must be positive");
    if (face.s.IsNull() || face.s.ShapeType() != TopAbs_FACE) fail("only a face can be wrapped");
    const TopoDS_Face flat = TopoDS::Face(face.s);
    const gp_Pnt origin(frame[0], frame[1], frame[2]);
    const gp_Dir axis(frame[3], frame[4], frame[5]);
    const gp_Dir toward(frame[6], frame[7], frame[8]);
    if (std::abs(gp_Vec(axis).Dot(gp_Vec(toward))) > 1e-9) {
      fail("the side of the cylinder must be square to its axis");
    }
    Roll roll;
    roll.origin = origin;
    roll.axis = gp_Vec(axis);
    roll.across = gp_Vec(axis).Crossed(gp_Vec(toward));
    roll.radius = radius;
    // the X direction points away from the touching line, so that the seam is behind
    const Handle(Geom_Surface) surface =
        new Geom_CylindricalSurface(gp_Ax3(origin, axis, toward.Reversed()), radius);

    const TopoDS_Wire outer = BRepTools::OuterWire(flat);
    if (outer.IsNull()) fail("the profile has no outline");
    const TopoDS_Wire outline = rolled_wire(outer, flat, surface, roll, reverse);
    std::vector<TopoDS_Wire> holes;
    for (TopExp_Explorer w(flat, TopAbs_WIRE); w.More(); w.Next()) {
      const TopoDS_Wire inner = TopoDS::Wire(w.Current());
      if (inner.IsSame(outer)) continue;
      TopoDS_Wire hole = rolled_wire(inner, flat, surface, roll, reverse);
      // a hole must run the other way round from an outline: when the wire alone would bound a
      // face of its own, it is turned round
      BRepBuilderAPI_MakeFace alone(surface, hole, true);
      if (alone.IsDone() && ShapeAnalysis::IsOuterBound(alone.Face())) hole.Reverse();
      holes.push_back(hole);
    }
    const double flat_area = area_of(flat);
    // the holes as worked out, and if that does not give the right face, the other way round
    TopoDS_Face out;
    for (int attempt = 0; attempt < (holes.empty() ? 1 : 2); ++attempt) {
      BRepBuilderAPI_MakeFace made(surface, outline, true);
      if (!made.IsDone()) fail("the outline cannot be made a face on the cylinder");
      for (TopoDS_Wire hole : holes) {
        if (attempt == 1) hole.Reverse();
        made.Add(hole);
      }
      TopoDS_Shape face = made.Face();
      BRepLib::BuildCurves3d(face);
      ShapeFix_Shape fix(face);
      fix.Perform();
      face = fix.Shape();
      TopExp_Explorer f(face, TopAbs_FACE);
      if (!f.More()) continue;
      const TopoDS_Face candidate = TopoDS::Face(f.Current());
      // rolling does not stretch: the right face has the flat face's area
      if (BRepCheck_Analyzer(candidate).IsValid() &&
          std::abs(area_of(candidate) - flat_area) <= 1e-4 * std::max(flat_area, 1.0)) {
        out = candidate;
        break;
      }
    }
    if (out.IsNull()) {
      fail(holes.empty() ? "the wrapped profile does not make a valid face of the same area"
                         : "the wrapped profile with its holes does not make a valid face of the "
                           "same area");
    }
    return std::make_unique<Shape>(out);
  } catch (const Standard_Failure& e) {
    const char* text = e.GetMessageString();
    fail(std::string("Wrap failed in the kernel") +
         (text != nullptr && *text != '\0' ? std::string(": ") + text : std::string()));
  }
}

}  // namespace sf
