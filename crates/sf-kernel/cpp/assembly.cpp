// STEP as an assembly. See shim.h.
//
// The product tree of a STEP file, read through OpenCASCADE's document layer:
// which part is placed where and how many times, with names and colours. This
// follows the old app's reader step by step; the choices that are not obvious
// (what counts as a part's colour, which name wins) are described where they
// are made.

#include "sf-kernel/cpp/shim.h"
#include "sf-kernel/src/ffi.rs.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <map>
#include <stdexcept>
#include <string>
#include <vector>

#include <BRepBuilderAPI_GTransform.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <DESTEP_Parameters.hxx>
#include <IFSelect_ReturnStatus.hxx>
#include <Quantity_Color.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <STEPCAFControl_Writer.hxx>
#include <Standard_Failure.hxx>
#include <TCollection_AsciiString.hxx>
#include <TCollection_ExtendedString.hxx>
#include <TDF_Label.hxx>
#include <TDF_LabelSequence.hxx>
#include <TDataStd_Name.hxx>
#include <TDocStd_Document.hxx>
#include <TopAbs_ShapeEnum.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopoDS_Shape.hxx>
#include <UnitsMethods_LengthUnit.hxx>
#include <XCAFDoc_ColorTool.hxx>
#include <XCAFDoc_ColorType.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <gp_Trsf.hxx>

namespace sf {

namespace {

[[noreturn]] void fail(const std::string& message) { throw std::runtime_error(message); }

std::string basename_of(const std::string& path) {
  const auto at = path.find_last_of("/\\");
  return at == std::string::npos ? path : path.substr(at + 1);
}

// Python's str.strip() for the whitespace that can occur in a name.
std::string stripped(const std::string& s) {
  const char* blank = " \t\n\r\f\v";
  const auto a = s.find_first_not_of(blank);
  if (a == std::string::npos) return "";
  const auto b = s.find_last_not_of(blank);
  return s.substr(a, b - a + 1);
}

// "#rrggbb" in sRGB, the way STEP colours are shown. OpenCASCADE keeps colours
// linear, so they are converted.
std::string hex_of(const Quantity_Color& colour) {
  double r, g, b;
  colour.Values(r, g, b, Quantity_TOC_sRGB);
  auto byte = [](double v) { return std::max(0, std::min(255, static_cast<int>(std::nearbyint(v * 255.0)))); };
  char buf[16];
  std::snprintf(buf, sizeof buf, "#%02x%02x%02x", byte(r), byte(g), byte(b));
  return buf;
}

}  // namespace


namespace {

std::string name_of(const TDF_Label& label, const std::string& fallback) {
  Handle(TDataStd_Name) found;
  if (label.FindAttribute(TDataStd_Name::GetID(), found)) {
    const TCollection_AsciiString text(found->Get());  // to UTF-8
    const std::string name = stripped(text.ToCString());
    if (!name.empty()) return name;
  }
  return fallback;
}

// What a part is painted: its own colour; else whichever colour most of its
// sub-shapes carry; else whichever most of its first 400 faces carry. With a
// tie, the one met first wins.
std::string colour_of(const TDF_Label& label, const TopoDS_Shape& shape,
                      const Handle(XCAFDoc_ColorTool) & colours) {
  const XCAFDoc_ColorType kinds[2] = {XCAFDoc_ColorSurf, XCAFDoc_ColorGen};
  Quantity_Color colour;
  for (auto kind : kinds) {
    if (XCAFDoc_ColorTool::GetColor(label, kind, colour)) return hex_of(colour);
  }
  std::vector<std::pair<std::string, int>> tally;
  auto count = [&](const std::string& hex) {
    for (auto& entry : tally) {
      if (entry.first == hex) {
        ++entry.second;
        return;
      }
    }
    tally.emplace_back(hex, 1);
  };
  TDF_LabelSequence subs;
  XCAFDoc_ShapeTool::GetSubShapes(label, subs);
  for (int i = 1; i <= subs.Length(); ++i) {
    for (auto kind : kinds) {
      if (XCAFDoc_ColorTool::GetColor(subs.Value(i), kind, colour)) {
        count(hex_of(colour));
        break;
      }
    }
  }
  if (tally.empty()) {
    int looked = 0;
    for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More() && looked < 400; ex.Next(), ++looked) {
      for (auto kind : kinds) {
        if (colours->GetColor(ex.Current(), kind, colour)) {
          count(hex_of(colour));
          break;
        }
      }
    }
  }
  if (tally.empty()) return "";
  std::size_t best = 0;
  for (std::size_t i = 1; i < tally.size(); ++i) {
    if (tally[i].second > tally[best].second) best = i;
  }
  return tally[best].first;
}

}  // namespace

std::unique_ptr<StepModel> read_step_model(rust::Str path_text) {
  try {
    const std::string path(path_text);
    const std::string base = basename_of(path);
    Handle(TDocStd_Document) document = new TDocStd_Document(TCollection_ExtendedString("XmlOcaf"));
    STEPCAFControl_Reader reader;
    reader.SetNameMode(true);
    reader.SetColorMode(true);
    if (reader.ReadFile(path.c_str()) != IFSelect_RetDone) fail("could not read " + base + " as STEP");
    if (!reader.Transfer(document)) fail(base + " has nothing in it Norse ParaCAD can use");

    Handle(XCAFDoc_ShapeTool) shapes = XCAFDoc_DocumentTool::ShapeTool(document->Main());
    Handle(XCAFDoc_ColorTool) colours = XCAFDoc_DocumentTool::ColorTool(document->Main());

    auto model = std::make_unique<StepModel>();
    std::map<int, std::size_t> made;  // label tag -> product

    // each distinct product once, however many times it is placed
    struct Walk {
      StepModel& model;
      std::map<int, std::size_t>& made;
      const Handle(XCAFDoc_ColorTool) & colours;

      std::size_t product(const TDF_Label& label) {
        const int key = label.Tag();
        auto it = made.find(key);
        if (it != made.end()) return it->second;
        const std::size_t index = model.products.size();
        model.products.emplace_back();
        made[key] = index;
        model.products[index].key = key;
        if (XCAFDoc_ShapeTool::IsAssembly(label)) {
          model.products[index].is_assembly = true;
          model.products[index].name = name_of(label, "Assembly " + std::to_string(key));
          TDF_LabelSequence parts;
          XCAFDoc_ShapeTool::GetComponents(label, parts);
          for (int i = 1; i <= parts.Length(); ++i) {
            const TDF_Label component = parts.Value(i);
            TDF_Label referred;
            XCAFDoc_ShapeTool::GetReferredShape(component, referred);
            const std::size_t child = product(referred);
            const gp_Trsf t = XCAFDoc_ShapeTool::GetLocation(component).Transformation();
            ChildData c;
            c.parent = index;
            c.product = child;
            c.name = name_of(component, model.products[child].name);
            for (int r = 1; r <= 3; ++r) {
              for (int col = 1; col <= 3; ++col) c.matrix[(r - 1) * 3 + (col - 1)] = t.Value(r, col);
            }
            c.translation[0] = t.TranslationPart().X();
            c.translation[1] = t.TranslationPart().Y();
            c.translation[2] = t.TranslationPart().Z();
            c.scale = t.ScaleFactor();
            c.negative = t.IsNegative();
            model.children.push_back(c);
          }
        } else {
          const TopoDS_Shape shape = XCAFDoc_ShapeTool::GetShape(label);
          model.products[index].name = name_of(label, "Part " + std::to_string(key));
          model.products[index].shape = shape;
          model.products[index].colour = colour_of(label, shape, colours);
        }
        return index;
      }
    } walk{*model, made, colours};

    TDF_LabelSequence free;
    shapes->GetFreeShapes(free);
    for (int i = 1; i <= free.Length(); ++i) model->roots.push_back(walk.product(free.Value(i)));
    return model;
  } catch (const Standard_Failure& e) {
    const char* text = e.GetMessageString();
    fail(text != nullptr && *text != '\0' ? std::string(text) : std::string(e.DynamicType()->Name()));
  }
}

std::size_t model_product_count(const StepModel& m) { return m.products.size(); }

StepProduct model_product(const StepModel& m, std::size_t index) {
  const ProductData& p = m.products.at(index);
  StepProduct out;
  out.key = p.key;
  out.name = rust::String(p.name);
  out.is_assembly = p.is_assembly;
  out.colour = rust::String(p.colour);
  return out;
}

std::size_t model_child_count(const StepModel& m) { return m.children.size(); }

StepChild model_child(const StepModel& m, std::size_t index) {
  const ChildData& c = m.children.at(index);
  StepChild out;
  out.parent = c.parent;
  out.product = c.product;
  out.name = rust::String(c.name);
  for (int i = 0; i < 9; ++i) out.matrix[i] = c.matrix[i];
  for (int i = 0; i < 3; ++i) out.translation[i] = c.translation[i];
  out.scale = c.scale;
  out.negative = c.negative;
  return out;
}

rust::Vec<std::size_t> model_roots(const StepModel& m) {
  rust::Vec<std::size_t> out;
  for (auto r : m.roots) out.push_back(r);
  return out;
}

std::unique_ptr<Shape> model_shape(const StepModel& m, std::size_t product) {
  const ProductData& p = m.products.at(product);
  if (p.is_assembly || p.shape.IsNull()) fail("this product has no shape of its own");
  return std::make_unique<Shape>(p.shape);
}

// A copy of a shape moved by a transformation, which may mirror it. A mirrored
// placement cannot be expressed as a position and a rotation, so the part is
// mirrored into a copy of its own instead.
std::unique_ptr<Shape> transformed_copy(const Shape& a, rust::Slice<const double> matrix,
                                        rust::Slice<const double> translation) {
  try {
    if (matrix.size() != 9 || translation.size() != 3) fail("a transformation needs 9 and 3 numbers");
    gp_Trsf t;
    t.SetValues(matrix[0], matrix[1], matrix[2], translation[0], matrix[3], matrix[4], matrix[5],
                translation[1], matrix[6], matrix[7], matrix[8], translation[2]);
    return std::make_unique<Shape>(BRepBuilderAPI_Transform(a.s, t, true).Shape());
  } catch (const Standard_Failure& e) {
    const char* text = e.GetMessageString();
    fail(text != nullptr && *text != '\0' ? std::string(text) : std::string(e.DynamicType()->Name()));
  }
}

// ------------------------------------------------------------------ writing

struct StepOut::Doc {
  Handle(TDocStd_Document) document;
  Handle(XCAFDoc_ShapeTool) shapes;
  Handle(XCAFDoc_ColorTool) colours;
  std::vector<TDF_Label> labels;  // the products made, by number
  std::vector<bool> assemblies;   // which of them are assemblies
};

StepOut::StepOut() = default;
StepOut::~StepOut() = default;

namespace {

[[noreturn]] void fail_occt(const Standard_Failure& e) {
  const char* text = e.GetMessageString();
  fail(text != nullptr && *text != '\0' ? std::string(text) : std::string(e.DynamicType()->Name()));
}

void name_label(const TDF_Label& label, rust::Str name) {
  const std::string text(name);
  if (!text.empty()) TDataStd_Name::Set(label, TCollection_ExtendedString(text.c_str(), Standard_True));
}

// "#rrggbb" (sRGB, as the reader gives it back), or nothing
void paint_label(StepOut::Doc& d, const TDF_Label& label, rust::Str colour) {
  const std::string hex(colour);
  if (hex.size() != 7 || hex[0] != '#') return;
  unsigned int r = 0, g = 0, b = 0;
  if (std::sscanf(hex.c_str() + 1, "%02x%02x%02x", &r, &g, &b) != 3) return;
  const Quantity_Color c(r / 255.0, g / 255.0, b / 255.0, Quantity_TOC_sRGB);
  d.colours->SetColor(label, c, XCAFDoc_ColorSurf);
}

StepOut::Doc& doc_of(StepOut& out) {
  if (!out.doc) fail("the STEP document was not started");
  return *out.doc;
}

const TDF_Label& product_of(StepOut::Doc& d, std::size_t index) {
  if (index >= d.labels.size()) fail("no such product in the STEP document");
  return d.labels[index];
}

}  // namespace

std::unique_ptr<StepOut> step_out_new() {
  try {
    auto out = std::make_unique<StepOut>();
    out->doc = std::make_unique<StepOut::Doc>();
    out->doc->document = new TDocStd_Document(TCollection_ExtendedString("XmlOcaf"));
    out->doc->shapes = XCAFDoc_DocumentTool::ShapeTool(out->doc->document->Main());
    out->doc->colours = XCAFDoc_DocumentTool::ColorTool(out->doc->document->Main());
    // the shapes are in millimetres; the writer converts to the unit asked for
    XCAFDoc_DocumentTool::SetLengthUnit(out->doc->document, 1.0, UnitsMethods_LengthUnit_Millimeter);
    return out;
  } catch (const Standard_Failure& e) {
    fail_occt(e);
  }
}

std::size_t step_out_part(StepOut& out, const Shape& shape, rust::Str name, rust::Str colour) {
  try {
    StepOut::Doc& d = doc_of(out);
    if (shape.s.IsNull()) fail("a part to write has no shape");
    // not an assembly: a compound stays one part with several solids in it
    const TDF_Label label = d.shapes->AddShape(shape.s, Standard_False);
    if (label.IsNull()) fail("the part could not be added to the STEP document");
    name_label(label, name);
    paint_label(d, label, colour);
    d.labels.push_back(label);
    d.assemblies.push_back(false);
    return d.labels.size() - 1;
  } catch (const Standard_Failure& e) {
    fail_occt(e);
  }
}

std::size_t step_out_assembly(StepOut& out, rust::Str name) {
  try {
    StepOut::Doc& d = doc_of(out);
    const TDF_Label label = d.shapes->NewShape();
    name_label(label, name);
    d.labels.push_back(label);
    d.assemblies.push_back(true);
    return d.labels.size() - 1;
  } catch (const Standard_Failure& e) {
    fail_occt(e);
  }
}

void step_out_component(StepOut& out, std::size_t assembly, std::size_t product,
                        rust::Slice<const double> matrix, rust::Slice<const double> translation,
                        rust::Str name) {
  try {
    StepOut::Doc& d = doc_of(out);
    if (matrix.size() != 9 || translation.size() != 3) fail("a placement needs 9 and 3 numbers");
    const TDF_Label parent = product_of(d, assembly);
    const TDF_Label child = product_of(d, product);
    // (an assembly starts as an empty shape: the document tool makes it an assembly with its
    // first component, so which products are assemblies is kept here)
    if (!d.assemblies[assembly]) fail("components go into an assembly, not a part");
    gp_Trsf t;
    t.SetValues(matrix[0], matrix[1], matrix[2], translation[0], matrix[3], matrix[4], matrix[5],
                translation[1], matrix[6], matrix[7], matrix[8], translation[2]);
    if (t.IsNegative() || std::abs(t.ScaleFactor() - 1.0) > 1e-9) {
      fail("a STEP placement is a rotation and a shift only (mirror the part into a copy first)");
    }
    const TDF_Label component = d.shapes->AddComponent(parent, child, TopLoc_Location(t));
    if (component.IsNull()) fail("the component could not be added to the STEP document");
    name_label(component, name);
  } catch (const Standard_Failure& e) {
    fail_occt(e);
  }
}

void step_out_write(const StepOut& out, rust::Str path, bool inch) {
  try {
    if (!out.doc) fail("the STEP document was not started");
    StepOut::Doc& d = *out.doc;
    d.shapes->UpdateAssemblies();
    DESTEP_Parameters params;
    params.WriteSchema = DESTEP_Parameters::WriteMode_StepSchema_AP214IS;
    params.WriteUnit = inch ? UnitsMethods_LengthUnit_Inch : UnitsMethods_LengthUnit_Millimeter;
    params.WriteAssembly = DESTEP_Parameters::WriteMode_Assembly_Auto;
    params.WriteName = true;
    params.WriteColor = true;
    STEPCAFControl_Writer writer;
    writer.SetNameMode(true);
    writer.SetColorMode(true);
    if (!writer.Transfer(d.document, params, STEPControl_AsIs)) fail("STEP transfer failed");
    if (writer.Write(std::string(path).c_str()) != IFSelect_RetDone) fail("could not write STEP file");
  } catch (const Standard_Failure& e) {
    fail_occt(e);
  }
}

}  // namespace sf
