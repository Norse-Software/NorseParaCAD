// Threads on a cone (wave 2, agent 2.2): the ridge of a tapered thread, such as a tapered pipe
// thread (1 in 16 on the diameter), carried along a conical helix.
//
// The helix is a straight line on the unrolled cone (Geom_ConicalSurface with the semi-angle whose
// tangent is the change of radius per unit of length along the axis), so it climbs the same lead
// every turn while its radius grows (or shrinks) by the taper times the lead. The trapezoid of the
// profile lies in the plane through the axis, its flanks square to the axis as a tapered thread's
// are (not square to the cone), and is carried with the binormal held along Z, as for the
// cylindrical thread ridge in shim.cpp: it keeps its shape and is only moved outwards (or inwards)
// with the helix.

#include "sf-kernel/cpp/shim.h"
#include "sf-kernel/src/ffi.rs.h"

#include <cmath>
#include <stdexcept>
#include <string>

#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepLib.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <GCE2d_MakeSegment.hxx>
#include <Geom2d_TrimmedCurve.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom_Surface.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Standard_Failure.hxx>
#include <gp_Ax3.hxx>
#include <gp_Dir.hxx>
#include <gp_Pnt.hxx>
#include <gp_Pnt2d.hxx>

namespace sf {

namespace {

[[noreturn]] void thread_fail(const std::string& message) { throw std::runtime_error(message); }

}  // namespace

std::unique_ptr<Shape> thread_ridge_tapered(double r_in, double r_out, double w_in, double w_out,
                                            double pitch, double length, double taper) {
  try {
    // a negative pitch winds the other way round (a left-hand thread), made as such rather than
    // mirrored
    const double lead = std::abs(pitch);
    const double sense = pitch < 0.0 ? -1.0 : 1.0;
    if (!(r_in > 0.0 && r_out > r_in && w_in > 0.0 && w_out > 0.0 && lead > 0.0 &&
          length > 0.0)) {
      thread_fail("a thread needs positive sizes, the outer radius above the inner");
    }
    if (!(std::abs(taper) < 1.0)) {
      thread_fail("a tapered thread needs a taper below 1 (the change of radius per length)");
    }
    if (!(r_in + taper * length > 0.0)) {
      thread_fail("the tapered thread would close up on its axis before its end");
    }
    BRepBuilderAPI_MakePolygon poly;
    poly.Add(gp_Pnt(r_in, 0.0, -w_in / 2.0));
    poly.Add(gp_Pnt(r_out, 0.0, -w_out / 2.0));
    poly.Add(gp_Pnt(r_out, 0.0, w_out / 2.0));
    poly.Add(gp_Pnt(r_in, 0.0, w_in / 2.0));
    poly.Close();
    if (!poly.IsDone()) thread_fail("the thread profile could not be made");
    // r = r_in + v sin(a), z = v cos(a): dr/dz = tan(a) = taper
    const double angle = std::atan(taper);
    Handle(Geom_Surface) surface;
    if (std::abs(taper) > 1e-12) {
      surface = new Geom_ConicalSurface(gp_Ax3(), angle, r_in);
    } else {
      surface = new Geom_CylindricalSurface(gp_Ax3(), r_in);
    }
    Handle(Geom2d_TrimmedCurve) line =
        GCE2d_MakeSegment(gp_Pnt2d(0.0, 0.0),
                          gp_Pnt2d(sense * 2.0 * M_PI * (length / lead), length / std::cos(angle)))
            .Value();
    BRepBuilderAPI_MakeEdge edge(line, surface);
    if (!edge.IsDone()) thread_fail("the tapered thread's helix could not be made");
    BRepLib::BuildCurves3d(edge.Edge());
    BRepOffsetAPI_MakePipeShell shell(BRepBuilderAPI_MakeWire(edge.Edge()).Wire());
    shell.SetMode(gp_Dir(0.0, 0.0, 1.0));
    shell.Add(poly.Wire(), false, false);
    shell.Build();
    if (!shell.IsDone()) thread_fail("the tapered thread could not be swept");
    shell.MakeSolid();
    return std::make_unique<Shape>(shell.Shape());
  } catch (const Standard_Failure& e) {
    const char* text = e.GetMessageString();
    thread_fail(text != nullptr && *text != '\0' ? std::string(text)
                                                 : std::string(e.DynamicType()->Name()));
  }
}

}  // namespace sf
