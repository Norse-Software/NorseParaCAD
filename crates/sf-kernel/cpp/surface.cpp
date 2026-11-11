// Surface modelling (F13.6). See shim.h.
//
// Surfaces are faces and shells that bound no volume: a patch filled into a loop of edges, a face
// grown past its edges, faces sewn together along the edges they share, a closed set of them made
// into a solid, a surface given a thickness. Each operation checks its result with the shape
// checker and says in words what is wrong (free edges left by a stitch, a patch that would not
// build) rather than handing back a broken shape.

#include "sf-kernel/cpp/shim.h"
#include "sf-kernel/src/ffi.rs.h"

#include <stdexcept>
#include <string>

#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepGProp.hxx>
#include <BRepLib.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepOffsetAPI_MakeFilling.hxx>
#include <TopTools_ListOfShape.hxx>
#include <BRepOffsetAPI_MakePipe.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <ShapeAnalysis_FreeBounds.hxx>
#include <TopTools_HSequenceOfShape.hxx>
#include <TopoDS_Wire.hxx>
#include <BRepOffset_MakeOffset.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Edge.hxx>
#include <GProp_GProps.hxx>
#include <GeomAbs_Shape.hxx>
#include <ShapeFix_Shape.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_IndexedDataMapOfShapeListOfShape.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Shell.hxx>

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

void must_be_valid(const TopoDS_Shape& s, const std::string& what) {
  if (s.IsNull()) fail(what + " made nothing");
  BRepCheck_Analyzer check(s);
  if (!check.IsValid()) fail(what + " made a shape the checker does not accept");
}

int count(const TopoDS_Shape& s, TopAbs_ShapeEnum kind) {
  int n = 0;
  for (TopExp_Explorer e(s, kind); e.More(); e.Next()) ++n;
  return n;
}

}  // namespace

std::size_t free_edge_count(const Shape& a) {
  if (a.s.IsNull()) return 0;
  TopTools_IndexedDataMapOfShapeListOfShape map;
  TopExp::MapShapesAndAncestors(a.s, TopAbs_EDGE, TopAbs_FACE, map);
  std::size_t n = 0;
  for (int i = 1; i <= map.Extent(); ++i) {
    // a seam edge is met twice by one face: it is not free
    if (map(i).Extent() == 1 && !BRep_Tool::IsClosed(TopoDS::Edge(map.FindKey(i)),
                                                     TopoDS::Face(map(i).First())))
      ++n;
  }
  return n;
}

std::unique_ptr<Shape> sew_faces(const Shape& a, double tolerance) {
  return guard("Stitch", [&] {
    if (count(a.s, TopAbs_FACE) == 0) fail("there are no faces to stitch");
    BRepBuilderAPI_Sewing sewing(tolerance);
    for (TopExp_Explorer e(a.s, TopAbs_FACE); e.More(); e.Next()) sewing.Add(e.Current());
    sewing.Perform();
    TopoDS_Shape out = sewing.SewedShape();
    must_be_valid(out, "Stitch");
    return wrapped(out);
  });
}

std::unique_ptr<Shape> solid_from_shell(const Shape& a) {
  return guard("Make solid", [&] {
    int shells = count(a.s, TopAbs_SHELL);
    if (shells != 1) {
      fail(shells == 0 ? std::string("the faces are not stitched into one shell")
                       : "the faces make " + std::to_string(shells) +
                             " separate shells, not one closed one");
    }
    std::size_t open = free_edge_count(a);
    if (open > 0) {
      fail("the surface is not closed: " + std::to_string(open) +
           " edge(s) belong to one face only");
    }
    TopoDS_Shell shell;
    for (TopExp_Explorer e(a.s, TopAbs_SHELL); e.More(); e.Next()) shell = TopoDS::Shell(e.Current());
    BRepBuilderAPI_MakeSolid maker(shell);
    if (!maker.IsDone()) fail("the closed shell could not be made a solid");
    TopoDS_Solid solid = maker.Solid();
    // the shell may face inwards: turn it so the solid has its volume outside in
    BRepLib::OrientClosedSolid(solid);
    GProp_GProps props;
    BRepGProp::VolumeProperties(solid, props);
    if (props.Mass() <= 0.0) fail("the closed surface encloses no volume");
    must_be_valid(solid, "Make solid");
    return wrapped(solid);
  });
}

std::unique_ptr<Shape> fill_edges(const Shape& edges) {
  return guard("Patch", [&] {
    int n = count(edges.s, TopAbs_EDGE);
    if (n == 0) fail("a patch needs the edges of a closed loop around it");
    // a loop that lies in a plane gets the plane itself, exactly; any other loop a filling surface
    {
      Handle(TopTools_HSequenceOfShape) loose = new TopTools_HSequenceOfShape();
      for (TopExp_Explorer e(edges.s, TopAbs_EDGE); e.More(); e.Next()) loose->Append(e.Current());
      Handle(TopTools_HSequenceOfShape) wires;
      ShapeAnalysis_FreeBounds::ConnectEdgesToWires(loose, 1e-6, false, wires);
      if (wires->Length() == 1) {
        const TopoDS_Wire w = TopoDS::Wire(wires->Value(1));
        if (BRep_Tool::IsClosed(w)) {
          BRepBuilderAPI_MakeFace flat(w, true);
          if (flat.IsDone()) {
            TopoDS_Face face = flat.Face();
            BRepCheck_Analyzer check(face);
            if (check.IsValid()) return wrapped(face);
          }
        }
      }
    }
    BRepOffsetAPI_MakeFilling filling;
    for (TopExp_Explorer e(edges.s, TopAbs_EDGE); e.More(); e.Next())
      filling.Add(TopoDS::Edge(e.Current()), GeomAbs_C0);
    filling.Build();
    if (!filling.IsDone()) fail("the edges do not close a loop a patch can fill");
    TopoDS_Shape out = filling.Shape();
    if (count(out, TopAbs_FACE) != 1) fail("the patch did not come out as one face");
    must_be_valid(out, "Patch");
    return wrapped(out);
  });
}

std::unique_ptr<Shape> extend_faces(const Shape& a, double length) {
  return guard("Extend", [&] {
    if (!(length > 0.0)) fail("the length to extend by must be positive");
    TopoDS_Compound out;
    BRep_Builder builder;
    builder.MakeCompound(out);
    int n = 0;
    for (TopExp_Explorer e(a.s, TopAbs_FACE); e.More(); e.Next()) {
      TopoDS_Face grown;
      BRepLib::ExtendFace(TopoDS::Face(e.Current()), length, true, true, true, true, grown);
      if (grown.IsNull()) fail("a face could not be extended");
      builder.Add(out, grown);
      ++n;
    }
    if (n == 0) fail("there is no face to extend");
    must_be_valid(out, "Extend");
    if (n == 1) {
      TopExp_Explorer only(out, TopAbs_FACE);
      return wrapped(only.Current());
    }
    return wrapped(out);
  });
}

std::unique_ptr<Shape> thicken_surface(const Shape& a, double offset) {
  return guard("Thicken", [&] {
    if (offset == 0.0) fail("the thickness must not be zero");
    if (count(a.s, TopAbs_FACE) == 0) fail("there is no surface to thicken");
    if (count(a.s, TopAbs_SOLID) > 0) fail("that is a solid, not a surface");
    TopoDS_Shape source = a.s;
    // a loose set of faces is sewn first: the offset needs them joined along their edges
    if (count(a.s, TopAbs_SHELL) != 1 && count(a.s, TopAbs_FACE) > 1) {
      BRepBuilderAPI_Sewing sewing(1e-6);
      for (TopExp_Explorer e(a.s, TopAbs_FACE); e.More(); e.Next()) sewing.Add(e.Current());
      sewing.Perform();
      source = sewing.SewedShape();
    }
    BRepOffset_MakeOffset maker;
    maker.Initialize(source, offset, 1e-6, BRepOffset_Skin, false, false, GeomAbs_Intersection,
                     true /* thickening */, false);
    maker.MakeOffsetShape();
    if (!maker.IsDone()) fail("the surface cannot be thickened that much here");
    TopoDS_Shape out = maker.Shape();
    if (count(out, TopAbs_SOLID) == 0) fail("thickening did not make a solid");
    must_be_valid(out, "Thicken");
    return wrapped(out);
  });
}

std::unique_ptr<Shape> pipe_surface(const Shape& profile, const Shape& path) {
  return guard("Surface sweep", [&] {
    TopoDS_Shape rim = profile.s;
    if (rim.IsNull() || count(rim, TopAbs_EDGE) == 0) fail("the profile has no edges to sweep");
    if (count(path.s, TopAbs_WIRE) == 0) fail("the path is not a wire");
    TopExp_Explorer w(path.s, TopAbs_WIRE);
    BRepOffsetAPI_MakePipe pipe(TopoDS::Wire(w.Current()), rim);
    pipe.Build();
    if (!pipe.IsDone()) fail("the profile cannot be swept along that path");
    TopoDS_Shape out = pipe.Shape();
    if (count(out, TopAbs_SOLID) > 0) fail("the sweep came out as a solid, not a surface");
    must_be_valid(out, "Surface sweep");
    return wrapped(out);
  });
}

std::unique_ptr<Shape> trim_surface(const Shape& surface, const Shape& tool, bool keep_inside) {
  return guard("Trim", [&] {
    if (count(surface.s, TopAbs_FACE) == 0) fail("there is no surface to trim");
    if (count(tool.s, TopAbs_FACE) == 0) fail("the tool has no faces to trim with");
    TopTools_ListOfShape arguments, tools;
    arguments.Append(surface.s);
    tools.Append(tool.s);
    TopoDS_Shape out;
    auto run = [&](BRepAlgoAPI_BooleanOperation& algo) {
      algo.SetArguments(arguments);
      algo.SetTools(tools);
      algo.SetFuzzyValue(1e-6);
      algo.SetNonDestructive(true);
      algo.Build();
      if (!algo.IsDone()) fail("the tool does not cut the surface cleanly");
      out = algo.Shape();
    };
    if (keep_inside) {
      BRepAlgoAPI_Common algo;
      run(algo);
    } else {
      BRepAlgoAPI_Cut algo;
      run(algo);
    }
    if (out.IsNull() || count(out, TopAbs_FACE) == 0) fail("nothing of the surface is left on that side");
    must_be_valid(out, "Trim");
    return wrapped(out);
  });
}

}  // namespace sf
