// Face functions and non-uniform scaling. See shim.h.
//
// Delete face heals the hole by growing the neighbouring faces until they meet (the defeaturing
// algorithm of the kernel); scale about a point with a different factor along each axis rebuilds
// the shape through a general transformation and then gives flat faces their plane back, because
// that transformation turns every surface into a free-form one.

#include "sf-kernel/cpp/shim.h"
#include "sf-kernel/src/ffi.rs.h"

#include <cmath>
#include <stdexcept>
#include <string>
#include <vector>

#include <BRepAlgoAPI_Defeaturing.hxx>
#include <BRepBuilderAPI_GTransform.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepGProp.hxx>
#include <BRepLib.hxx>
#include <BRepTools_ReShape.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <GProp_GProps.hxx>
#include <GeomLib_IsPlanarSurface.hxx>
#include <Geom_Plane.hxx>
#include <Geom_Surface.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ListOfShape.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_GTrsf.hxx>
#include <gp_Pln.hxx>
#include <gp_Trsf.hxx>
#include <ShapeFix_Shape.hxx>
#include <BRepTools.hxx>
#include <gp_Dir.hxx>
#include <gp_Vec.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepAlgoAPI_Splitter.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp_Face.hxx>
#include <BRepOffset_MakeOffset.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <Bnd_Box.hxx>
#include <GeomAPI_IntCS.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <Geom_Line.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <TopoDS_Compound.hxx>
#include <gp_Ax1.hxx>
#include <gp_Lin.hxx>
#include <algorithm>
#include <limits>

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

// Faces whose surface is a free-form patch that is in fact flat get a real plane again.
// Returns the shape unchanged when anything about it does not check out.
TopoDS_Shape restore_planes(const TopoDS_Shape& s) {
  BRepTools_ReShape reshape;
  bool any = false;
  for (TopExp_Explorer e(s, TopAbs_FACE); e.More(); e.Next()) {
    const TopoDS_Face face = TopoDS::Face(e.Current());
    Handle(Geom_Surface) surface = BRep_Tool::Surface(face);
    if (surface.IsNull() || !Handle(Geom_Plane)::DownCast(surface).IsNull()) continue;
    GeomLib_IsPlanarSurface test(surface, 1e-7);
    if (!test.IsPlanar()) continue;
    gp_Pln plane = test.Plan();
    // the plane must face the way the old surface's own (unflagged) normal does, so that the
    // loops of the face keep their direction on it
    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    gp_Pnt at;
    gp_Vec du, dv;
    surface->D1(0.5 * (u0 + u1), 0.5 * (v0 + v1), at, du, dv);
    if (du.Crossed(dv).Dot(gp_Vec(plane.Axis().Direction())) < 0.0) {
      gp_Dir flipped = plane.Axis().Direction().Reversed();
      plane = gp_Pln(plane.Location(), flipped);
    }
    TopoDS_Face fresh = BRepBuilderAPI_MakeFace(plane);
    BRep_Builder builder;
    for (TopExp_Explorer w(face.Oriented(TopAbs_FORWARD), TopAbs_WIRE); w.More(); w.Next())
      builder.Add(fresh, TopoDS::Wire(w.Current()));
    for (TopExp_Explorer ed(fresh, TopAbs_EDGE); ed.More(); ed.Next())
      BRepLib::BuildPCurveForEdgeOnPlane(TopoDS::Edge(ed.Current()), fresh);
    fresh.Orientation(face.Orientation());
    BRepLib::SameParameter(fresh, 1e-7, true);
    reshape.Replace(face, fresh);
    any = true;
  }
  if (!any) return s;
  TopoDS_Shape out = reshape.Apply(s);
  BRepCheck_Analyzer check(out);
  if (!check.IsValid()) return s;
  if (std::abs(volume_of(out) - volume_of(s)) > 1e-6 * std::max(1.0, std::abs(volume_of(s))))
    return s;
  return out;
}


// A point inside a face and the face's outward normal there (the face's own orientation counted).
struct Inner {
  bool found = false;
  gp_Pnt point;
  gp_Dir normal;
};

Inner inner_of(const TopoDS_Face& f) {
  Inner out;
  BRepTopAdaptor_FClass2d classifier(f, 1e-7);
  double u0, u1, v0, v1;
  BRepTools::UVBounds(f, u0, u1, v0, v1);
  BRepGProp_Face props(f);
  const int steps = 12;
  // the middle first, then a grid: the middle of most faces is on them
  for (int k = 0; k < steps * steps; ++k) {
    const int i = (k == 0) ? steps / 2 : 1 + (k - 1) / (steps - 1);
    const int j = (k == 0) ? steps / 2 : 1 + (k - 1) % (steps - 1);
    if (i >= steps) break;
    const double u = u0 + (u1 - u0) * i / steps;
    const double v = v0 + (v1 - v0) * j / steps;
    if (classifier.Perform(gp_Pnt2d(u, v)) != TopAbs_IN) continue;
    gp_Pnt p;
    gp_Vec n;
    props.Normal(u, v, p, n);
    if (n.Magnitude() < 1e-12) continue;
    out.found = true;
    out.point = p;
    out.normal = gp_Dir(n);
    return out;
  }
  return out;
}

// Whether `p` lies on face `f` (inside its bounds, within a small distance) with the face's
// outward normal there pointing the same way as `n`.
bool lies_on(const TopoDS_Face& f, const gp_Pnt& p, const gp_Dir& n) {
  Handle(Geom_Surface) surface = BRep_Tool::Surface(f);
  if (surface.IsNull()) return false;
  GeomAPI_ProjectPointOnSurf proj(p, surface);
  if (!proj.IsDone() || proj.NbPoints() == 0) return false;
  if (proj.LowerDistance() > 1e-5) return false;
  double u, v;
  proj.LowerDistanceParameters(u, v);
  BRepClass_FaceClassifier inside(f, gp_Pnt2d(u, v), 1e-6);
  if (inside.State() == TopAbs_OUT) return false;
  BRepGProp_Face props(f);
  gp_Pnt at;
  gp_Vec normal;
  props.Normal(u, v, at, normal);
  if (normal.Magnitude() < 1e-12) return false;
  return gp_Dir(normal).Dot(n) > 0.999;
}

double area_of_face(const TopoDS_Shape& f) {
  GProp_GProps props;
  BRepGProp::SurfaceProperties(f, props);
  return props.Mass();
}

gp_Pnt centre_of_face(const TopoDS_Shape& f) {
  GProp_GProps props;
  BRepGProp::SurfaceProperties(f, props);
  return props.CentreOfMass();
}

TopoDS_Shape first_solid(const TopoDS_Shape& s) {
  for (TopExp_Explorer e(s, TopAbs_SOLID); e.More(); e.Next()) return e.Current();
  return TopoDS_Shape();
}

// The solid an offset gave: a solid as it is, or a closed shell made one and turned outwards.
TopoDS_Shape solid_of_result(const TopoDS_Shape& s) {
  TopoDS_Shape solid = first_solid(s);
  if (!solid.IsNull()) return solid;
  for (TopExp_Explorer e(s, TopAbs_SHELL); e.More(); e.Next()) {
    BRepBuilderAPI_MakeSolid maker(TopoDS::Shell(e.Current()));
    if (!maker.IsDone()) continue;
    TopoDS_Solid made = maker.Solid();
    BRepLib::OrientClosedSolid(made);
    if (volume_of(made) > 1e-9) return made;
  }
  return TopoDS_Shape();
}

int count_of(const TopoDS_Shape& s, TopAbs_ShapeEnum kind) {
  TopTools_IndexedMapOfShape m;
  TopExp::MapShapes(s, kind, m);
  return m.Extent();
}

// Pieces fused back together into one solid, the faces they share merged away. Fails when they do
// not come out as one valid solid.
TopoDS_Shape fused(const std::vector<TopoDS_Shape>& pieces, const char* what) {
  if (pieces.empty()) fail(std::string(what) + " left nothing");
  TopoDS_Shape out = pieces[0];
  if (pieces.size() > 1) {
    TopTools_ListOfShape arguments, tools;
    arguments.Append(pieces[0]);
    for (std::size_t i = 1; i < pieces.size(); ++i) tools.Append(pieces[i]);
    BRepAlgoAPI_Fuse fuse;
    fuse.SetArguments(arguments);
    fuse.SetTools(tools);
    fuse.SetGlue(BOPAlgo_GlueShift);
    fuse.SetFuzzyValue(1e-6);
    fuse.SetRunParallel(false);
    fuse.Build();
    if (!fuse.IsDone() || fuse.Shape().IsNull())
      fail(std::string(what) + ": the pieces could not be joined again");
    out = fuse.Shape();
  }
  ShapeUpgrade_UnifySameDomain unify(out, true, true, false);
  unify.Build();
  if (!unify.Shape().IsNull()) out = unify.Shape();
  if (count_of(out, TopAbs_SOLID) != 1)
    fail(std::string(what) + " did not come out as one solid");
  out = first_solid(out);
  BRepCheck_Analyzer check(out);
  if (!check.IsValid()) {
    ShapeFix_Shape fixer(out);
    fixer.Perform();
    out = fixer.Shape();
    if (!BRepCheck_Analyzer(out).IsValid())
      fail(std::string(what) + " left a shape the checker does not accept");
  }
  return out;
}

TopoDS_Face big_plane(const gp_Pnt& p, const gp_Dir& n, double half) {
  return BRepBuilderAPI_MakeFace(gp_Pln(p, n), -half, half, -half, half).Face();
}

double size_of(const TopoDS_Shape& s) {
  Bnd_Box b;
  BRepBndLib::Add(s, b);
  if (b.IsVoid()) return 1.0;
  return std::sqrt(b.SquareExtent());
}

}  // namespace

std::unique_ptr<Shape> delete_faces(const Shape& body, rust::Slice<const std::int32_t> faces) {
  return guard("Delete face", [&] {
    if (body.s.IsNull()) fail("there is no body");
    if (faces.empty()) fail("no faces selected");
    const TopTools_IndexedMapOfShape& all = body.explored(TopAbs_FACE);
    BRepAlgoAPI_Defeaturing maker;
    maker.SetShape(body.s);
    maker.SetRunParallel(false);
    for (std::int32_t i : faces) {
      if (i < 0 || i >= all.Extent()) fail("face index out of range");
      maker.AddFaceToRemove(all.FindKey(i + 1));
    }
    maker.SetToFillHistory(false);
    maker.Build();
    if (maker.HasErrors() || maker.Shape().IsNull())
      fail("the neighbouring faces cannot be grown to close the gap left by the deleted face(s)");
    TopoDS_Shape out = maker.Shape();
    BRepCheck_Analyzer check(out);
    if (!check.IsValid()) {
      ShapeFix_Shape fixer(out);
      fixer.Perform();
      out = fixer.Shape();
      BRepCheck_Analyzer again(out);
      if (!again.IsValid()) fail("deleting the face(s) left a shape the checker does not accept");
    }
    if (volume_of(out) <= 1e-9) fail("nothing is left after deleting the face(s)");
    // a face that nothing can close over is left in place by the algorithm: that is no deletion
    int before = 0, after = 0;
    for (TopExp_Explorer e(body.s, TopAbs_FACE); e.More(); e.Next()) ++before;
    for (TopExp_Explorer e(out, TopAbs_FACE); e.More(); e.Next()) ++after;
    if (after >= before)
      fail("the neighbouring faces cannot be grown to close the gap left by the deleted face(s)");
    return wrapped(out);
  });
}

std::unique_ptr<Shape> scale_axes(const Shape& a, double sx, double sy, double sz, double ox,
                                  double oy, double oz) {
  return guard("Scale", [&] {
    if (a.s.IsNull()) fail("there is nothing to scale");
    if (!(sx > 0.0 && sy > 0.0 && sz > 0.0)) fail("the scale factors must be above zero");
    if (std::abs(sx - sy) < 1e-12 && std::abs(sy - sz) < 1e-12) {
      gp_Trsf t;
      t.SetScale(gp_Pnt(ox, oy, oz), sx);
      return wrapped(BRepBuilderAPI_Transform(a.s, t, true).Shape());
    }
    gp_GTrsf g;
    g.SetValue(1, 1, sx);
    g.SetValue(2, 2, sy);
    g.SetValue(3, 3, sz);
    g.SetValue(1, 4, ox * (1.0 - sx));
    g.SetValue(2, 4, oy * (1.0 - sy));
    g.SetValue(3, 4, oz * (1.0 - sz));
    BRepBuilderAPI_GTransform maker(a.s, g, true);
    if (!maker.IsDone() || maker.Shape().IsNull()) fail("the shape could not be transformed");
    TopoDS_Shape out = restore_planes(maker.Shape());
    BRepCheck_Analyzer check(out);
    if (!check.IsValid()) {
      ShapeFix_Shape fixer(out);
      fixer.Perform();
      out = fixer.Shape();
    }
    return wrapped(out);
  });
}

// ---------------------------------------------------------------- face lineage

// Which feature made each face of `after`, and which last changed it, given the same for the faces
// of `before` (in their explored order). A face that is the very same face as before keeps both. A
// face that lies on an old face (a point inside the one is on the other, the normals agreeing) was
// made by the old face's maker: a face cut smaller by a boolean, grown by a moved neighbour or
// trimmed by a fillet; it was changed by `id` unless it is the same size in the same place. Every
// other face was made by `id`. The list holds the makers, then the changers.
rust::Vec<std::int64_t> face_lineage(const Shape& before, rust::Slice<const std::int64_t> made,
                                     rust::Slice<const std::int64_t> changed, const Shape& after,
                                     std::int64_t id) {
  return guard("Face lineage", [&] {
    rust::Vec<std::int64_t> out;
    if (after.s.IsNull()) return out;
    const TopTools_IndexedMapOfShape& fresh = after.explored(TopAbs_FACE);
    const int n = fresh.Extent();
    std::vector<std::int64_t> maker(n, id), changer(n, id);
    if (!before.s.IsNull()) {
      const TopTools_IndexedMapOfShape& old = before.explored(TopAbs_FACE);
      const int m = old.Extent();
      if (static_cast<int>(made.size()) != m || static_cast<int>(changed.size()) != m)
        fail("the lineage does not match the faces");
      std::vector<Bnd_Box> boxes(m);
      std::vector<Inner> inners(m);
      std::vector<bool> inner_done(m, false);
      for (int j = 0; j < m; ++j) {
        BRepBndLib::Add(old.FindKey(j + 1), boxes[j]);
        boxes[j].Enlarge(1e-4);
      }
      for (int i = 0; i < n; ++i) {
        const TopoDS_Face g = TopoDS::Face(fresh.FindKey(i + 1));
        const int same = old.FindIndex(g);
        if (same > 0) {
          maker[i] = made[same - 1];
          changer[i] = changed[same - 1];
          continue;
        }
        Bnd_Box gb;
        BRepBndLib::Add(g, gb);
        gb.Enlarge(1e-4);
        const Inner gi = inner_of(g);
        for (int j = 0; j < m; ++j) {
          if (gb.IsOut(boxes[j])) continue;
          const TopoDS_Face f = TopoDS::Face(old.FindKey(j + 1));
          bool hit = gi.found && lies_on(f, gi.point, gi.normal);
          if (!hit) {
            if (!inner_done[j]) {
              inners[j] = inner_of(f);
              inner_done[j] = true;
            }
            hit = inners[j].found && lies_on(g, inners[j].point, inners[j].normal);
          }
          if (!hit) continue;
          maker[i] = made[j];
          const double a = area_of_face(g), b = area_of_face(f);
          const bool unchanged = std::abs(a - b) <= 1e-7 * std::max(1.0, b) &&
                                 centre_of_face(g).Distance(centre_of_face(f)) < 1e-6;
          changer[i] = unchanged ? changed[j] : id;
          break;
        }
      }
    }
    out.reserve(2 * n);
    for (auto v : maker) out.push_back(v);
    for (auto v : changer) out.push_back(v);
    return out;
  });
}

// ---------------------------------------------------------------- offset of faces

// The faces (by index) moved along their outward normals by `by` (one value for each, negative
// into the part), every other face staying on its own surface and the neighbours extended or
// trimmed to meet the moved faces: a flat face between sloping walls, a round face given a larger
// or smaller radius. Refused, saying so, when the neighbours cannot be made to meet.
std::unique_ptr<Shape> offset_faces(const Shape& body, rust::Slice<const std::int32_t> faces,
                                    rust::Slice<const double> by) {
  return guard("Move face", [&] {
    if (body.s.IsNull()) fail("there is no body");
    if (faces.empty() || faces.size() != by.size()) fail("no faces selected");
    const TopTools_IndexedMapOfShape& all = body.explored(TopAbs_FACE);
    BRepOffset_MakeOffset maker;
    maker.Initialize(body.s, 0.0, 1e-7, BRepOffset_Skin, Standard_True, Standard_False,
                     GeomAbs_Intersection);
    bool any = false;
    for (std::size_t k = 0; k < faces.size(); ++k) {
      const std::int32_t i = faces[k];
      if (i < 0 || i >= all.Extent()) fail("face index out of range");
      if (std::abs(by[k]) < 1e-9) continue;
      maker.SetOffsetOnFace(TopoDS::Face(all.FindKey(i + 1)), by[k]);
      any = true;
    }
    if (!any) return wrapped(body.s);
    maker.MakeOffsetShape();
    if (!maker.IsDone() || maker.Shape().IsNull())
      fail("the faces around the moved face cannot be extended or trimmed to meet it at that distance");
    TopoDS_Shape out = solid_of_result(maker.Shape());
    if (out.IsNull()) fail("moving the face did not leave a closed solid");
    if (!BRepCheck_Analyzer(out).IsValid()) {
      ShapeFix_Shape fixer(out);
      fixer.Perform();
      out = fixer.Shape();
      if (!BRepCheck_Analyzer(out).IsValid())
        fail("moving the face left a shape the checker does not accept");
    }
    if (volume_of(out) <= 1e-9) fail("nothing is left after moving the face");
    return wrapped(out);
  });
}

// ---------------------------------------------------------------- replace face by a curved one

// Flat face number `face` of the body put onto the surface of `target` (any kind: flat, round,
// free-form), the faces around it extended or trimmed to meet it. Seen along the face's normal,
// the target's surface must lie over every corner of the face. The surface is used only over the
// face and a margin round it, so it does not cut the body anywhere else.
std::unique_ptr<Shape> replace_face_by(const Shape& body, std::int32_t face, const Shape& target) {
  return guard("Replace face", [&] {
    if (body.s.IsNull()) fail("there is no body");
    const TopTools_IndexedMapOfShape& all = body.explored(TopAbs_FACE);
    if (face < 0 || face >= all.Extent()) fail("face index out of range");
    const TopoDS_Face f = TopoDS::Face(all.FindKey(face + 1));
    BRepAdaptor_Surface fs(f);
    if (fs.GetType() != GeomAbs_Plane) fail("only a flat face can be replaced");
    gp_Dir n = fs.Plane().Axis().Direction();
    if (f.Orientation() == TopAbs_REVERSED) n.Reverse();
    if (target.s.IsNull() || target.s.ShapeType() != TopAbs_FACE) fail("the replacing face is missing");
    const TopoDS_Face tf = TopoDS::Face(target.s);
    TopLoc_Location loc;
    Handle(Geom_Surface) surface = BRep_Tool::Surface(tf, loc);
    if (surface.IsNull()) fail("the replacing face has no surface");
    if (!loc.IsIdentity()) surface = Handle(Geom_Surface)::DownCast(surface->Transformed(loc.Transformation()));
    // where the lines along the normal through the corners and the middle of the face meet it
    std::vector<gp_Pnt> through;
    for (TopExp_Explorer v(f, TopAbs_VERTEX); v.More(); v.Next())
      through.push_back(BRep_Tool::Pnt(TopoDS::Vertex(v.Current())));
    const Inner middle = inner_of(f);
    if (middle.found) through.push_back(middle.point);
    double tmin = std::numeric_limits<double>::max(), tmax = -tmin;
    double u0 = 0.0, u1 = 0.0, v0 = 0.0, v1 = 0.0;
    const bool uper = surface->IsUPeriodic(), vper = surface->IsVPeriodic();
    const double up = uper ? surface->UPeriod() : 0.0, vp = vper ? surface->VPeriod() : 0.0;
    // a parameter of a closed surface brought within half a turn of `near`
    auto unwrap = [](double x, double near, double period) {
      if (period <= 0.0) return x;
      while (x - near > 0.5 * period) x -= period;
      while (near - x > 0.5 * period) x += period;
      return x;
    };
    // the meeting nearest to `p` of the line through it along the normal: (u, v, w)
    auto nearest = [&](const gp_Pnt& p, double& u, double& v, double& w) {
      Handle(Geom_Line) line = new Geom_Line(p, n);
      GeomAPI_IntCS meet(line, surface);
      if (!meet.IsDone() || meet.NbPoints() == 0) return false;
      int best = 0;
      for (int k = 1; k <= meet.NbPoints(); ++k) {
        double ku, kv, kw;
        meet.Parameters(k, ku, kv, kw);
        if (best == 0 || std::abs(kw) < std::abs(w)) {
          best = k;
          u = ku;
          v = kv;
          w = kw;
        }
      }
      return true;
    };
    bool first = true;
    for (const gp_Pnt& p : through) {
      double u = 0.0, v = 0.0, w = 0.0;
      if (!nearest(p, u, v, w))
        fail("the replacing face does not lie over the whole face (seen along the face's normal); pick a larger face or one that covers it");
      if (first) {
        u0 = u1 = u;
        v0 = v1 = v;
        first = false;
      } else {
        u = unwrap(u, u0, up);
        v = unwrap(v, v0, vp);
      }
      tmin = std::min(tmin, w);
      tmax = std::max(tmax, w);
      u0 = std::min(u0, u);
      u1 = std::max(u1, u);
      v0 = std::min(v0, v);
      v1 = std::max(v1, v);
    }
    if (tmax - tmin < 1e-9 && std::abs(tmax) < 1e-9) return wrapped(body.s);
    const double span = size_of(body.s);
    // a margin round the face, in the surface's own parameters
    double du = 0.25 * (u1 - u0) + 1e-3, dv = 0.25 * (v1 - v0) + 1e-3;
    double su0, su1, sv0, sv1;
    surface->Bounds(su0, su1, sv0, sv1);
    if (!Handle(Geom_Plane)::DownCast(surface).IsNull()) {
      du = std::max(du, 0.1 * span);
      dv = std::max(dv, 0.1 * span);
    }
    u0 -= du;
    u1 += du;
    v0 -= dv;
    v1 += dv;
    if (surface->IsUPeriodic()) {
      const double period = surface->UPeriod();
      if (u1 - u0 > period) {
        const double mid = 0.5 * (u0 + u1);
        u0 = mid - 0.5 * period + 1e-6;
        u1 = mid + 0.5 * period - 1e-6;
      }
    } else {
      u0 = std::max(u0, su0);
      u1 = std::min(u1, su1);
    }
    if (surface->IsVPeriodic()) {
      const double period = surface->VPeriod();
      if (v1 - v0 > period) {
        const double mid = 0.5 * (v0 + v1);
        v0 = mid - 0.5 * period + 1e-6;
        v1 = mid + 0.5 * period - 1e-6;
      }
    } else {
      v0 = std::max(v0, sv0);
      v1 = std::min(v1, sv1);
    }
    BRepBuilderAPI_MakeFace cutter_maker(surface, u0, u1, v0, v1, 1e-7);
    if (!cutter_maker.IsDone()) fail("the replacing surface could not be extended over the face");
    const TopoDS_Face cutter = cutter_maker.Face();
    // grow the body out past the surface first, where the surface lies outside it
    TopoDS_Shape grown = body.s;
    if (tmax > 1e-9) {
      BRepOffset_MakeOffset maker;
      maker.Initialize(body.s, 0.0, 1e-7, BRepOffset_Skin, Standard_True, Standard_False,
                       GeomAbs_Intersection);
      maker.SetOffsetOnFace(f, tmax + 0.05 * span + 0.5);
      maker.MakeOffsetShape();
      if (!maker.IsDone() || maker.Shape().IsNull())
        fail("the faces around the face cannot be extended to reach the replacing face");
      grown = solid_of_result(maker.Shape());
      if (grown.IsNull())
        fail("the faces around the face cannot be extended to reach the replacing face");
    }
    TopTools_ListOfShape arguments, tools;
    arguments.Append(grown);
    tools.Append(cutter);
    BRepAlgoAPI_Splitter splitter;
    splitter.SetArguments(arguments);
    splitter.SetTools(tools);
    splitter.SetFuzzyValue(1e-7);
    splitter.SetRunParallel(false);
    splitter.Build();
    if (!splitter.IsDone()) fail("the replacing surface could not cut the part");
    // a piece beyond the surface (seen along the normal) is the cap to take away
    std::vector<TopoDS_Shape> keep;
    int capped = 0;
    for (TopExp_Explorer e(splitter.Shape(), TopAbs_SOLID); e.More(); e.Next()) {
      GProp_GProps props;
      BRepGProp::VolumeProperties(e.Current(), props);
      const gp_Pnt c = props.CentreOfMass();
      double u = 0.0, v = 0.0, w = 0.0;
      bool beyond = false;
      if (nearest(c, u, v, w)) {
        u = unwrap(u, 0.5 * (u0 + u1), up);
        v = unwrap(v, 0.5 * (v0 + v1), vp);
        beyond = u >= u0 && u <= u1 && v >= v0 && v <= v1 && w < 0.0;
      }
      if (beyond) {
        ++capped;
      } else {
        keep.push_back(e.Current());
      }
    }
    if (capped == 0 || keep.empty())
      fail("the replacing surface does not cut across the part over the face");
    TopoDS_Shape out = fused(keep, "Replacing the face");
    if (volume_of(out) <= 1e-9) fail("nothing is left after replacing the face");
    return wrapped(out);
  });
}

// ---------------------------------------------------------------- split curves on a face

// Where `tool` (a surface or a solid) crosses `face`: the edges of the section, lying on the face.
std::unique_ptr<Shape> face_section(const Shape& face, const Shape& tool) {
  return guard("Split face", [&] {
    BRepAlgoAPI_Section section(face.s, tool.s, Standard_False);
    section.ComputePCurveOn1(Standard_True);
    section.Approximation(Standard_True);
    section.SetFuzzyValue(1e-7);
    section.Build();
    if (!section.IsDone()) fail("the cut could not be found on the face");
    return wrapped(section.Shape());
  });
}

// ---------------------------------------------------------------- bend a body

// The body bent about a line. `frame` holds a point on the line, the line's direction, the
// direction across it towards the part that moves, and the side the bend turns to (12 numbers).
// The plane through the line along `across` is the neutral surface: it keeps its length. The
// stretch from the line to `radius * angle` further on (the bend zone) is the cross-section there
// turned about an axis parallel to the line, `radius` away on the side it turns to; the part past
// the zone is carried round with it. A zone of the same cross-section all along is turned
// exactly; one whose section changes smoothly (a taper, a loft) is lofted through its sections
// turned to their places (see below). Holes, steps and sections that fall apart are refused.
std::unique_ptr<Shape> bend_body(const Shape& body, rust::Slice<const double> frame, double radius,
                                 double angle) {
  return guard("Bend", [&] {
    if (body.s.IsNull()) fail("there is no body");
    if (frame.size() != 12) fail("the bend line is not given");
    if (!(radius > 0.0)) fail("the bend radius must be above zero");
    if (!(angle > 0.0) || angle >= 2.0 * M_PI) fail("the bend angle must be above 0 and below 360 degrees");
    const gp_Pnt o(frame[0], frame[1], frame[2]);
    const gp_Dir t(frame[3], frame[4], frame[5]);
    const gp_Dir a(frame[6], frame[7], frame[8]);
    const gp_Dir u(frame[9], frame[10], frame[11]);
    if (std::abs(t.Dot(a)) > 1e-6 || std::abs(t.Dot(u)) > 1e-6 || std::abs(a.Dot(u)) > 1e-6)
      fail("the bend directions are not square to one another");
    const double length = radius * angle;
    const double span = size_of(body.s);
    const double half = 4.0 * span + 4.0 * length + 100.0;
    const gp_Pnt o2 = o.Translated(gp_Vec(a) * length);
    TopTools_ListOfShape arguments, tools;
    arguments.Append(body.s);
    tools.Append(big_plane(o, a, half));
    tools.Append(big_plane(o2, a, half));
    BRepAlgoAPI_Splitter splitter;
    splitter.SetArguments(arguments);
    splitter.SetTools(tools);
    splitter.SetFuzzyValue(1e-7);
    splitter.SetRunParallel(false);
    splitter.Build();
    if (!splitter.IsDone()) fail("the body could not be cut at the bend line");
    std::vector<TopoDS_Shape> fixed, zone, moving;
    for (TopExp_Explorer e(splitter.Shape(), TopAbs_SOLID); e.More(); e.Next()) {
      GProp_GProps props;
      BRepGProp::VolumeProperties(e.Current(), props);
      const double s = gp_Vec(o, props.CentreOfMass()).Dot(gp_Vec(a));
      if (s < 0.0)
        fixed.push_back(e.Current());
      else if (s < length)
        zone.push_back(e.Current());
      else
        moving.push_back(e.Current());
    }
    if (fixed.empty()) fail("there is nothing of the body before the bend line");
    if (zone.empty()) fail("the body does not reach across the bend line");
    if (moving.empty())
      fail("the bend zone (radius x angle long) runs past the end of the body; use a smaller radius or angle, or move the line");
    // the cross-section where the zone starts and where it ends
    TopoDS_Shape start = BRepAlgoAPI_Common(body.s, big_plane(o, a, half)).Shape();
    TopoDS_Shape end = BRepAlgoAPI_Common(body.s, big_plane(o2, a, half)).Shape();
    const double sa = area_of_face(start), ea = area_of_face(end);
    double zv = 0.0;
    for (const auto& z : zone) zv += volume_of(z);
    const double tol = 1e-6 * std::max(1.0, sa * length);
    if (sa <= 1e-9) fail("the body has no cross-section at the bend line");
    const bool constant =
        std::abs(sa - ea) <= 1e-6 * std::max(1.0, sa) && std::abs(zv - sa * length) <= tol &&
        centre_of_face(start).Translated(gp_Vec(a) * length).Distance(centre_of_face(end)) <= 1e-6;
    const gp_Ax1 axis(o.Translated(gp_Vec(u) * radius), a.Crossed(u));
    BRepBuilderAPI_MakeEdge axis_edge(gp_Lin(axis), -half, half);
    // a section must stay on one side of the axis, the near one
    auto stays_off_axis = [&](const TopoDS_Shape& section, const gp_Vec& shift) {
      BRepExtrema_DistShapeShape gap(BRepBuilderAPI_Transform(section, [&] {
                                       gp_Trsf t;
                                       t.SetTranslation(shift);
                                       return t;
                                     }()).Shape(),
                                     axis_edge.Edge());
      const gp_Pnt c = centre_of_face(section).Translated(shift);
      if (!gap.IsDone() || gap.Value() < 1e-6 || gp_Vec(o, c).Dot(gp_Vec(u)) > radius)
        fail("the bend radius is smaller than the body is thick on the inside of the bend; use a larger radius");
    };
    TopoDS_Shape bent_zone;
    if (constant) {
      stays_off_axis(start, gp_Vec(0, 0, 0));
      BRepPrimAPI_MakeRevol revol(start, axis, angle);
      if (!revol.IsDone()) fail("the bend zone could not be turned");
      bent_zone = revol.Shape();
    } else {
      // a section that changes along the zone (a taper, a loft): the sections at even steps
      // through the zone, each turned to its place round the axis, lofted through. By Pappus with
      // a changing section the bent zone holds the integral of area x (distance of the section's
      // centroid from the axis) over the angle; the loft must come within 0.1 % of it, and the
      // straight zone must hold the integral of the areas along it, or something sudden (a hole,
      // a step) lies between the sections and the bend is refused.
      const int steps = std::max(8, static_cast<int>(std::ceil(angle / (5.0 * M_PI / 180.0))));
      const int count = steps % 2 == 0 ? steps : steps + 1;  // even, for Simpson's rule
      BRepOffsetAPI_ThruSections loft(Standard_True, Standard_False, 1e-6);
      std::vector<double> areas, arms;
      int sides = -1;
      for (int i = 0; i <= count; ++i) {
        const double s = length * i / count;
        const TopoDS_Shape cut =
            i == 0 ? start
                   : (i == count ? end
                                 : BRepAlgoAPI_Common(body.s, big_plane(o.Translated(gp_Vec(a) * s), a, half))
                                       .Shape());
        TopTools_IndexedMapOfShape faces, wires, edges;
        TopExp::MapShapes(cut, TopAbs_FACE, faces);
        TopExp::MapShapes(cut, TopAbs_WIRE, wires);
        if (faces.Extent() != 1 || wires.Extent() != 1)
          fail("the body does not keep the same cross-section outline through the bend zone (a hole or slot there, or it falls apart); a hole cannot be bent: move the line, or add the hole after the bend");
        TopExp::MapShapes(wires(1), TopAbs_EDGE, edges);
        if (sides < 0) sides = edges.Extent();
        if (edges.Extent() != sides)
          fail("the body does not keep the same cross-section outline through the bend zone (it gains or loses sides there); move the line, or add that shape after the bend");
        const gp_Vec shift = gp_Vec(a) * (-s);
        stays_off_axis(faces(1), shift);
        gp_Trsf back_s;
        back_s.SetTranslation(shift);
        gp_Trsf turn_s;
        turn_s.SetRotation(axis, s / radius);
        loft.AddWire(TopoDS::Wire(BRepBuilderAPI_Transform(wires(1), turn_s * back_s, true).Shape()));
        areas.push_back(area_of_face(faces(1)));
        const gp_Pnt c = centre_of_face(faces(1)).Translated(shift);
        arms.push_back(gp_Lin(axis).Distance(c));
      }
      auto simpson = [&](auto value) {
        double sum = 0.0;
        for (int i = 0; i <= count; ++i) sum += (i == 0 || i == count ? 1.0 : (i % 2 == 1 ? 4.0 : 2.0)) * value(i);
        return sum / (3.0 * count);
      };
      const double straight = simpson([&](int i) { return areas[i]; }) * length;
      if (std::abs(straight - zv) > 1e-3 * std::max(zv, 1e-9))
        fail("the body does not keep the same cross-section outline through the bend zone (a step or a feature lies between the sections); only a section that changes smoothly can be bent: move the line, or add that shape after the bend");
      loft.CheckCompatibility(Standard_True);
      loft.Build();
      if (!loft.IsDone()) fail("the bend zone could not be followed round with its changing section");
      bent_zone = loft.Shape();
      const double want = simpson([&](int i) { return areas[i] * arms[i]; }) * angle;
      BRepCheck_Analyzer check(bent_zone);
      if (!check.IsValid() || std::abs(volume_of(bent_zone) - want) > 1e-3 * want)
        fail("the bend zone with its changing section came out wrong; use a larger radius or a smaller angle");
    }
    gp_Trsf back;
    back.SetTranslation(gp_Vec(a) * (-length));
    gp_Trsf turn;
    turn.SetRotation(axis, angle);
    const gp_Trsf carry = turn * back;
    std::vector<TopoDS_Shape> pieces = fixed;
    pieces.push_back(bent_zone);
    for (const auto& m : moving) pieces.push_back(BRepBuilderAPI_Transform(m, carry, true).Shape());
    TopoDS_Shape out = fused(pieces, "Bending the body");
    return wrapped(out);
  });
}

}  // namespace sf
