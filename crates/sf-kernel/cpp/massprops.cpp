// Volume, centre and inertia of each solid of a shape (mass properties). See shim.h.
//
// OpenCASCADE gives the matrix of inertia about the solid's own centre of volume, with axes
// parallel to the model's, for a density of 1. A free-form face is integrated again by the
// adaptive rule, and that answer is used when the two differ, as the measured volume does.

#include "sf-kernel/cpp/shim.h"
#include "sf-kernel/src/ffi.rs.h"

#include <cmath>
#include <stdexcept>

#include <BRepAdaptor_Surface.hxx>
#include <BRepGProp.hxx>
#include <GProp_GProps.hxx>
#include <GeomAbs_SurfaceType.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Face.hxx>
#include <gp_Mat.hxx>
#include <gp_Pnt.hxx>

namespace sf {

namespace {

bool freeform(const TopoDS_Shape& s) {
  for (TopExp_Explorer e(s, TopAbs_FACE); e.More(); e.Next()) {
    const GeomAbs_SurfaceType t = BRepAdaptor_Surface(TopoDS::Face(e.Current())).GetType();
    if (t == GeomAbs_BSplineSurface || t == GeomAbs_BezierSurface) return true;
  }
  return false;
}

double trace(const GProp_GProps& p) {
  const gp_Mat m = p.MatrixOfInertia();
  return m.Value(1, 1) + m.Value(2, 2) + m.Value(3, 3);
}

GProp_GProps solid_props(const TopoDS_Shape& s) {
  GProp_GProps props;
  BRepGProp::VolumeProperties(s, props);
  if (!freeform(s)) return props;
  GProp_GProps fine;
  BRepGProp::VolumeProperties(s, fine, 1e-9, false, false);
  const bool differs =
      std::abs(fine.Mass() - props.Mass()) > 1e-5 * std::abs(fine.Mass()) ||
      std::abs(trace(fine) - trace(props)) > 1e-5 * std::abs(trace(fine));
  return differs ? fine : props;
}

}  // namespace

// Ten numbers for each solid: volume, centre x y z, then Ixx Iyy Izz Ixy Ixz Iyz of the
// matrix of inertia about that centre (the off-diagonal entries as the matrix holds them).
rust::Vec<double> solid_moments(const Shape& a) {
  try {
    rust::Vec<double> out;
    for (TopExp_Explorer e(a.s, TopAbs_SOLID); e.More(); e.Next()) {
      const GProp_GProps p = solid_props(e.Current());
      const gp_Pnt c = p.CentreOfMass();
      const gp_Mat m = p.MatrixOfInertia();
      // a solid turned inside out comes with every sign reversed
      const double sign = p.Mass() < 0.0 ? -1.0 : 1.0;
      out.push_back(sign * p.Mass());
      out.push_back(c.X());
      out.push_back(c.Y());
      out.push_back(c.Z());
      out.push_back(sign * m.Value(1, 1));
      out.push_back(sign * m.Value(2, 2));
      out.push_back(sign * m.Value(3, 3));
      out.push_back(sign * m.Value(1, 2));
      out.push_back(sign * m.Value(1, 3));
      out.push_back(sign * m.Value(2, 3));
    }
    return out;
  } catch (const Standard_Failure& f) {
    throw std::runtime_error(f.GetMessageString());
  }
}

}  // namespace sf
