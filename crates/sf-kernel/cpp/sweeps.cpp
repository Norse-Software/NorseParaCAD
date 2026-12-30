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
//
// The guided sweep carries one profile along a path while an auxiliary spine says which way the
// profile is turned (BRepOffsetAPI_MakePipeShell::SetMode with an auxiliary spine, paired by the
// plane square to the path): either a guide curve drawn by the user (the profile turns to keep
// pointing at it; the sizing variant is skinned through placed copies, see scaled_pipe), or, for a twist, a curve
// made here: a point at a fixed distance from the path in a frame that does not turn about the
// path (the rotation minimising frame, double reflection method) turned on by the share of the
// twist angle at that length. OpenCASCADE 7.9.3 has no twist law in the pipe shell; this is how
// the twist is made.

#include "sf-kernel/cpp/shim.h"
#include "sf-kernel/src/ffi.rs.h"

#include <cmath>
#include <stdexcept>
#include <string>
#include <vector>

#include <BRepAdaptor_CompCurve.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <gp_Ax3.hxx>
#include <gp_Trsf.hxx>
#include <BRepTools.hxx>
#include <GCPnts_UniformAbscissa.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <Geom_BSplineCurve.hxx>
#include <TColgp_HArray1OfPnt.hxx>
#include <TColStd_HArray1OfReal.hxx>
#include <TopoDS_Face.hxx>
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
#include <gp_Ax1.hxx>

#include <algorithm>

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

namespace {

// The auxiliary spine of a twist: for each point of the path, a point `reach` away from it in the
// plane square to the path, turned on by `twist` x (share of the path's length) from a frame that
// does not turn about the path. The path must be smooth (no corners: the frame would jump).
TopoDS_Wire twist_spine(const TopoDS_Wire& path, double twist, double reach) {
  BRepAdaptor_CompCurve curve(path, true);
  const double length = GCPnts_AbscissaPoint::Length(curve);
  if (!(length > 1e-9)) fail("the path has no length");
  const int n = 241;
  GCPnts_UniformAbscissa even(curve, n);
  if (!even.IsDone() || even.NbPoints() != n) fail("the path could not be divided evenly");
  std::vector<gp_Pnt> x(n);
  std::vector<gp_Vec> t(n);
  for (int i = 0; i < n; ++i) {
    gp_Vec d;
    curve.D1(even.Parameter(i + 1), x[i], d);
    if (d.Magnitude() < 1e-12) fail("the path has a point with no direction");
    t[i] = d.Normalized();
  }
  // a corner is a jump in direction between neighbours far larger than the bend of a smooth path
  {
    BRepTools_WireExplorer we(path);
    gp_Vec before;
    bool have = false;
    for (; we.More(); we.Next()) {
      BRepAdaptor_Curve c(we.Current());
      gp_Pnt p;
      gp_Vec a, b;
      const bool rev = we.Current().Orientation() == TopAbs_REVERSED;
      c.D1(rev ? c.LastParameter() : c.FirstParameter(), p, a);
      c.D1(rev ? c.FirstParameter() : c.LastParameter(), p, b);
      if (rev) {
        a.Reverse();
        b.Reverse();
      }
      if (have && a.Magnitude() > 1e-12 && before.Magnitude() > 1e-12 &&
          a.Normalized().Dot(before.Normalized()) < std::cos(M_PI / 180.0))
        fail("a twisted sweep needs a smooth path; this one has a sharp corner (round it with an arc)");
      before = b;
      have = true;
    }
  }
  // a first direction square to the path
  gp_Vec r = t[0].Crossed(gp_Vec(0, 0, 1));
  if (r.Magnitude() < 1e-6) r = t[0].Crossed(gp_Vec(1, 0, 0));
  r.Normalize();
  Handle(TColgp_HArray1OfPnt) points = new TColgp_HArray1OfPnt(1, n);
  Handle(TColStd_HArray1OfReal) at = new TColStd_HArray1OfReal(1, n);
  for (int i = 0; i < n; ++i) {
    if (i > 0) {
      // double reflection: carry r from x[i-1] to x[i] without turning it about the path
      const gp_Vec v1(x[i - 1], x[i]);
      const double c1 = v1.SquareMagnitude();
      if (c1 > 1e-24) {
        const gp_Vec rl = r - v1 * (2.0 / c1 * v1.Dot(r));
        const gp_Vec tl = t[i - 1] - v1 * (2.0 / c1 * v1.Dot(t[i - 1]));
        const gp_Vec v2 = t[i] - tl;
        const double c2 = v2.SquareMagnitude();
        r = c2 > 1e-24 ? rl - v2 * (2.0 / c2 * v2.Dot(rl)) : rl;
      }
      // keep it square to the path despite rounding
      r = r - t[i] * r.Dot(t[i]);
      if (r.Magnitude() < 1e-12) fail("the path turned too sharply for a twist");
      r.Normalize();
    }
    const gp_Vec s = t[i].Crossed(r);
    const double share = double(i) / double(n - 1);
    const double a = twist * share;
    const gp_Vec out = (r * std::cos(a) + s * std::sin(a)) * reach;
    points->SetValue(i + 1, x[i].Translated(out));
    at->SetValue(i + 1, share * length);
  }
  GeomAPI_Interpolate fit(points, at, false, 1e-9);
  fit.Perform();
  if (!fit.IsDone()) fail("the twist could not be laid along the path");
  BRepBuilderAPI_MakeEdge edge(fit.Curve());
  if (!edge.IsDone()) fail("the twist could not be laid along the path");
  return BRepBuilderAPI_MakeWire(edge.Edge()).Wire();
}

// Where the guide crosses the plane through `x` square to `t`: the crossing nearest to `x`.
bool guide_in_plane(const BRepAdaptor_CompCurve& guide, const gp_Pnt& x, const gp_Vec& t, gp_Pnt& out) {
  const double g0 = guide.FirstParameter(), g1 = guide.LastParameter();
  const int m = 600;
  auto side = [&](double u) { return gp_Vec(x, guide.Value(u)).Dot(t); };
  double best = 1e300;
  bool found = false;
  double ua = g0, fa = side(g0);
  for (int k = 1; k <= m; ++k) {
    const double ub = g0 + (g1 - g0) * k / m, fb = side(ub);
    if ((fa <= 0.0 && fb >= 0.0) || (fa >= 0.0 && fb <= 0.0)) {
      double lo = ua, hi = ub, flo = fa;
      for (int it = 0; it < 60; ++it) {
        const double mid = 0.5 * (lo + hi), fm = side(mid);
        if ((flo <= 0.0) == (fm <= 0.0)) {
          lo = mid;
          flo = fm;
        } else {
          hi = mid;
        }
      }
      const gp_Pnt p = guide.Value(0.5 * (lo + hi));
      if (p.Distance(x) < best) {
        best = p.Distance(x);
        out = p;
        found = true;
      }
    }
    ua = ub;
    fa = fb;
  }
  return found;
}

// One wire carried along the path and sized so that the rim point that starts on the guide stays
// on it: copies of the wire put in the plane square to the path at even steps of length, turned
// towards the guide and scaled about the path by the guide's distance over its first distance,
// and skinned. (OpenCASCADE's own contact mode, BRepFill_ContactOnBorder with one profile, gives
// "impossible contact" for a plain straight guide in 7.9.3; this does not depend on it.)
TopoDS_Shape scaled_pipe(const TopoDS_Wire& spine, const TopoDS_Wire& guide, const TopoDS_Wire& w) {
  BRepAdaptor_CompCurve path(spine, true);
  BRepAdaptor_CompCurve rail(guide, true);
  const int n = 41;
  GCPnts_UniformAbscissa even(path, n);
  if (!even.IsDone() || even.NbPoints() != n) fail("the path could not be divided evenly");
  BRepOffsetAPI_ThruSections skin(true, false, 1e-6);
  gp_Ax3 first;
  double first_reach = 0.0;
  for (int i = 0; i < n; ++i) {
    gp_Pnt x;
    gp_Vec t;
    path.D1(even.Parameter(i + 1), x, t);
    if (t.Magnitude() < 1e-12) fail("the path has a point with no direction");
    t.Normalize();
    gp_Pnt g;
    if (!guide_in_plane(rail, x, t, g))
      fail("the guide does not reach every part of the path; draw it beside the path from the start to the end");
    gp_Vec out(x, g);
    out -= t * out.Dot(t);
    const double reach = out.Magnitude();
    if (reach < 1e-9) fail("the guide touches the path; keep it beside the path");
    const gp_Ax3 here(x, gp_Dir(t), gp_Dir(out));
    if (i == 0) {
      first = here;
      first_reach = reach;
      skin.AddWire(w);
      continue;
    }
    gp_Trsf move;
    move.SetDisplacement(first, here);
    gp_Trsf size;
    size.SetScale(x, reach / first_reach);
    BRepBuilderAPI_Transform copy(w, size.Multiplied(move), true);
    skin.AddWire(TopoDS::Wire(copy.Shape()));
  }
  skin.CheckCompatibility(false);
  skin.Build();
  if (!skin.IsDone()) fail("the profile could not be carried along the path while touching the guide");
  TopoDS_Shape out = skin.Shape();
  if (volume_of(out) < 0.0) out.Reverse();
  return out;
}

// One wire carried along the path, turned (and with `scaled`, sized) by the auxiliary spine,
// closed into a solid with positive volume.
TopoDS_Shape guided_pipe(const TopoDS_Wire& spine, const TopoDS_Wire& aux, const TopoDS_Wire& w,
                         bool scaled) {
  if (scaled) return scaled_pipe(spine, aux, w);
  BRepOffsetAPI_MakePipeShell shell(spine);
  // paired by the plane square to the path, which is exact for the twist
  shell.SetMode(aux, false, BRepFill_NoContact);
  shell.Add(w, false, false);
  shell.SetTolerance(1e-6, 1e-6, 1e-4);
  shell.SetMaxSegments(200);
  shell.Build();
  if (!shell.IsDone())
    fail("the profile could not be carried along the path; check that the guide (or twist) stays clear of the path and the profile does not cross itself on the way");
  if (!shell.MakeSolid()) fail("the sweep could not be closed into a solid");
  TopoDS_Shape out = shell.Shape();
  if (volume_of(out) < 0.0) out.Reverse();
  return out;
}

}  // namespace

// Where a sweep would fold through itself. The profile is carried along the path in the frame
// that does not turn about it (turned on by `twist` over the length), and at every bend each of
// its points must stay nearer to the path than the bend's centre, on that side. Returns the worst
// reach and the radius of that bend, or radius 0.
Vec3 sweep_fold(const Shape& profile, const Shape& path, double twist) {
  return guard("Sweep", [&] {
    const Vec3 none{0.0, 0.0, 0.0};
    if (path.s.IsNull() || path.s.ShapeType() != TopAbs_WIRE || profile.s.IsNull()) return none;
    // points of the profile's outline
    std::vector<gp_Pnt> outline;
    for (TopExp_Explorer ex(profile.s, TopAbs_EDGE); ex.More(); ex.Next()) {
      const TopoDS_Edge edge = TopoDS::Edge(ex.Current());
      if (BRep_Tool::Degenerated(edge)) continue;
      BRepAdaptor_Curve c(edge);
      const int n = 96;
      for (int i = 0; i <= n; ++i)
        outline.push_back(c.Value(c.FirstParameter() + (c.LastParameter() - c.FirstParameter()) * i / n));
    }
    if (outline.empty()) return none;
    gp_XYZ sum(0, 0, 0);
    for (const auto& p : outline) sum += p.XYZ();
    const gp_Pnt middle(sum / static_cast<double>(outline.size()));

    // the path as points and directions, in the order it is walked
    struct At {
      gp_Pnt p;
      gp_Vec t;     // unit direction
      gp_Vec bend;  // curvature vector: towards the centre, 1 / radius long
    };
    std::vector<At> walk;
    const int steps = 200;
    for (BRepTools_WireExplorer we(TopoDS::Wire(path.s)); we.More(); we.Next()) {
      BRepAdaptor_Curve c(we.Current());
      const bool rev = we.Current().Orientation() == TopAbs_REVERSED;
      const bool straight = c.GetType() == GeomAbs_Line;
      const int n = straight ? 1 : steps;
      for (int i = 0; i <= n; ++i) {
        const double s = static_cast<double>(rev ? n - i : i) / n;
        gp_Pnt p;
        gp_Vec d1, d2;
        c.D2(c.FirstParameter() + (c.LastParameter() - c.FirstParameter()) * s, p, d1, d2);
        const double speed = d1.Magnitude();
        if (speed < 1e-12) continue;
        const gp_Vec t = d1 / speed;
        const gp_Vec bend = (d2 - t * d2.Dot(t)) / (speed * speed);
        walk.push_back({p, rev ? t.Reversed() : t, bend});
      }
    }
    if (walk.size() < 2) return none;
    // start from the end of the path that the profile sits at
    if (walk.back().p.Distance(middle) + 1e-9 < walk.front().p.Distance(middle)) {
      std::reverse(walk.begin(), walk.end());
      for (auto& at : walk) at.t.Reverse();
    }
    double length = 0.0;
    for (std::size_t i = 1; i < walk.size(); ++i) length += walk[i].p.Distance(walk[i - 1].p);
    if (!(length > 1e-9)) return none;

    std::vector<gp_Vec> arm;
    for (const auto& q : outline) {
      const gp_Vec v(walk.front().p, q);
      arm.push_back(v - walk.front().t * v.Dot(walk.front().t));
    }
    double travelled = 0.0, ratio = 0.0;
    Vec3 worst = none;
    for (std::size_t i = 0; i < walk.size(); ++i) {
      if (i > 0) {
        travelled += walk[i].p.Distance(walk[i - 1].p);
        const gp_Vec axis = walk[i - 1].t.Crossed(walk[i].t);
        const double angle = walk[i - 1].t.Angle(walk[i].t);
        if (axis.Magnitude() > 1e-12 && angle > 1e-12) {
          gp_Trsf turn;
          turn.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(axis)), angle);
          for (auto& a : arm) a.Transform(turn);
        }
      }
      const double k = walk[i].bend.Magnitude();
      if (k < 1e-9) continue;
      const gp_Vec inward = walk[i].bend / k;
      gp_Trsf turn;
      turn.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(walk[i].t)), twist * travelled / length);
      double reach = 0.0;
      for (const auto& a : arm) reach = std::max(reach, a.Transformed(turn).Dot(inward));
      const double here = reach * k;
      if (here > 1.0 + 1e-6 && here > ratio) {
        ratio = here;
        worst = Vec3{reach, 1.0 / k, 0.0};
      }
    }
    return worst;
  });
}

std::unique_ptr<Shape> guided_sweep(const Shape& profile, const Shape& path, const Shape& guide,
                                    std::int32_t mode, double twist) {
  return guard("Sweep", [&] {
    if (path.s.IsNull() || path.s.ShapeType() != TopAbs_WIRE) fail("the sweep path is not a curve");
    if (profile.s.IsNull()) fail("the profile is empty");
    const TopoDS_Wire spine = TopoDS::Wire(path.s);
    const bool scaled = mode == 2;
    TopoDS_Wire aux;
    if (mode == 0) {
      if (!std::isfinite(twist)) fail("the twist is not a number");
      double reach = 0.0;
      for (TopExp_Explorer ex(profile.s, TopAbs_WIRE); ex.More(); ex.Next())
        reach = std::max(reach, size_of(ex.Current()));
      aux = twist_spine(spine, twist, std::max(reach, 1.0));
    } else {
      if (guide.s.IsNull() || guide.s.ShapeType() != TopAbs_WIRE) fail("the guide is not a curve");
      aux = TopoDS::Wire(guide.s);
      if (gap(aux, spine) < 1e-6 * size_of(spine))
        fail("the guide touches the path; draw it beside the path, so that it says which way the profile turns");
    }
    // the faces of the profile, each its outer rim and its holes
    std::vector<TopoDS_Face> faces;
    for (TopExp_Explorer ex(profile.s, TopAbs_FACE); ex.More(); ex.Next()) faces.push_back(TopoDS::Face(ex.Current()));
    if (faces.empty()) fail("the profile has no closed region to sweep");
    TopoDS_Shape result;
    for (const auto& face : faces) {
      const TopoDS_Wire outer = BRepTools::OuterWire(face);
      if (scaled) {
        if (gap(outer, aux) > 1e-4 * std::max(size_of(outer), 1.0))
          fail("a guide that sizes the profile must start on the profile's rim; move its first point onto the outline");
      }
      TopoDS_Shape solid = guided_pipe(spine, aux, outer, scaled);
      for (TopExp_Explorer ex(face, TopAbs_WIRE); ex.More(); ex.Next()) {
        const TopoDS_Wire w = TopoDS::Wire(ex.Current());
        if (w.IsSame(outer)) continue;
        BRepAlgoAPI_Cut cut(solid, guided_pipe(spine, aux, w, scaled));
        if (!cut.IsDone()) fail("a hole in the profile could not be carried along");
        solid = cut.Shape();
      }
      if (result.IsNull()) {
        result = solid;
      } else {
        BRepAlgoAPI_Fuse fuse(result, solid);
        if (!fuse.IsDone()) fail("the regions of the profile could not be joined");
        result = fuse.Shape();
      }
    }
    return wrapped(must_be_good(result, true, "The sweep"));
  });
}

}  // namespace sf
