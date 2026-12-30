//! Drawing standards, styles, templates and title blocks: put ISO, ANSI or DIN (or a style set of
//! the user's) on a drawing, change one style, save the styles as the user's own, save a sheet as
//! a template and start sheets or drawings from one, and build an own title block with fields
//! bound to properties. The numbers are in `crate::standards`.

use std::path::PathBuf;

use super::*;
use crate::model::{PROMPTED, PROPERTY, STATIC, TextField, TitleBlock, standard_title_block};
use crate::standards::{
    self, ARROWS, LINE_TYPES, ROLES, STANDARDS, STYLE_EXT, StyleSet, TEMPLATE_EXT, Template,
};

/// The key the name of the drawing's style set is kept under in the document ("" or missing: the
/// standard's own styles).
const STYLE_NAME: &str = "drawing_style";

fn style_name(session: &Session, doc: &str) -> String {
    session
        .entry(Some(doc))
        .ok()
        .and_then(|(_, e)| {
            e.doc
                .model
                .get(STYLE_NAME)
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

fn set_style_name(session: &mut Session, doc: &str, name: &str) -> Result<(), CommandError> {
    session
        .document_mut(Some(doc))?
        .model
        .insert(STYLE_NAME.into(), json!(name));
    Ok(())
}

fn folder(given: Option<&str>, templates: bool) -> PathBuf {
    given
        .filter(|s| !s.trim().is_empty())
        .map_or_else(|| standards::user_folder(templates), PathBuf::from)
}

fn style_sets(dir: &std::path::Path) -> (Vec<(PathBuf, StyleSet)>, Vec<String>) {
    standards::read_folder(dir, STYLE_EXT, StyleSet::from_json)
}

fn templates(dir: &std::path::Path) -> (Vec<(PathBuf, Template)>, Vec<String>) {
    standards::read_folder(dir, TEMPLATE_EXT, Template::from_json)
}

fn file_error(path: &std::path::Path, e: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        "file_error",
        format!("could not write {}: {e}", path.display()),
    )
}

fn write_json(path: &std::path::Path, v: &Value) -> Result<(), CommandError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| file_error(dir, e))?;
    }
    let text = serde_json::to_string_pretty(v).unwrap_or_default();
    std::fs::write(path, text).map_err(|e| file_error(path, e))
}

fn check_name(name: &str, what: &str) -> Result<String, CommandError> {
    let n = name.trim();
    if n.is_empty() {
        return Err(invalid(format!("Give the {what} a name.")));
    }
    if n.chars().count() > 60 {
        return Err(invalid(format!("A {what} name is at most 60 letters.")));
    }
    Ok(n.to_owned())
}

// ------------------------------------------------------------------ reading

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    /// A drawing whose standard, styles and title blocks are given too. The active document when
    /// it is a drawing and this is left out.
    doc: Option<String>,
    /// The folder of the user's style sets. The settings folder's `drawing-styles` when left out.
    folder: Option<String>,
}

fn standard_list(session: &mut Session, i: ListInput) -> CommandResult {
    let dir = folder(i.folder.as_deref(), false);
    let (sets, bad) = style_sets(&dir);
    let mut out = json!({
        "standards": STANDARDS.iter().filter_map(|n| standards::standard(n)).map(|s| standards::standard_json(&s)).collect::<Vec<_>>(),
        "line_types": LINE_TYPES, "arrows": ARROWS,
        "roles": ROLES.iter().map(|(k, n)| json!({"key": k, "name": n})).collect::<Vec<_>>(),
        "styles_folder": dir.display().to_string(),
        "style_sets": sets.iter().map(|(p, s)| json!({"name": s.name, "base": s.base,
            "description": s.description, "path": p.display().to_string()})).collect::<Vec<_>>(),
        "unreadable": bad,
    });
    // the drawing, when there is one to speak of
    let doc = match i.doc.as_deref() {
        Some(d) => Some(drawing_id(session, Some(d))?),
        None => drawing_id(session, None).ok(),
    };
    if let Some(doc) = doc {
        let name = style_name(session, &doc);
        let (_, b) = built(session, Some(&doc))?;
        let d = &b.drawing;
        let sheet = d.active();
        let mut keys: Vec<String> = crate::model::PROPERTY_KEYS
            .iter()
            .map(|k| (*k).to_owned())
            .collect();
        if let Some(s) = sheet {
            for k in b.props.get(&s.id).into_iter().flat_map(|p| p.keys()) {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
        }
        let values = sheet.map(|s| {
            let model = b.props.get(&s.id).cloned().unwrap_or_default();
            crate::fields::properties_for(d, s, &b.ctx, &model)
        });
        out["drawing"] = json!({
            "doc": doc, "standard": d.standard, "style_name": name, "angle": d.angle(),
            "styles": standards::styles_json(&d.styles),
            "title_blocks": Value::Object(d.title_blocks.iter().map(|(k, t)| (k.clone(), t.to_json())).collect()),
            "borders": d.borders.keys().collect::<Vec<_>>(),
            "sheet": sheet.map(|s| json!({"id": s.id, "name": s.name, "size": s.size,
                "orientation": s.orientation, "border": s.border, "title_block": s.title_block})),
            "keys": keys,
            "values": values.map(|v| props_json(&v)),
        });
    }
    Ok(Output::new(out))
}

// ------------------------------------------------------------------ standards and styles

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetStandardInput {
    doc: Option<String>,
    /// `ISO`, `ANSI` or `DIN`, or the name of one of the user's style sets.
    standard: String,
    /// The folder of the user's style sets. The settings folder's when left out.
    folder: Option<String>,
}

fn set_standard(session: &mut Session, i: SetStandardInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let set_name = if let Some(s) = standards::standard(&i.standard) {
        standards::apply_standard(&mut d, &s);
        String::new()
    } else {
        let dir = folder(i.folder.as_deref(), false);
        let (sets, _) = style_sets(&dir);
        let Some((_, set)) = sets.into_iter().find(|(_, s)| s.name == i.standard) else {
            return Err(CommandError::new(
                "not_found",
                format!("There is no standard or style set `{}`.", i.standard),
            )
            .with_hint(format!(
                "The standards are ISO, ANSI and DIN; the style sets are kept in {}.",
                dir.display()
            )));
        };
        d.standard = set.base.clone();
        let mut all = crate::model::default_styles();
        all.extend(set.styles);
        d.styles = all;
        set.name
    };
    store(session, &doc, &d)?;
    set_style_name(session, &doc, &set_name)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(
        &b,
        json!({"standard": b.drawing.standard, "style_name": set_name, "angle": b.drawing.angle(),
               "styles": standards::styles_json(&b.drawing.styles)}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetStyleInput {
    doc: Option<String>,
    /// Which style: visible, hidden, outline, smooth, centre, dimension, text, border, section,
    /// hatch.
    style: String,
    /// Pen width in millimetres, 0.05 to 5.
    line_width: Option<f64>,
    /// continuous, dashed, chain, double_chain or dotted.
    line_type: Option<String>,
    /// Text height in millimetres, 0.5 to 50.
    text_height: Option<f64>,
    /// The arrowhead's length as drawn on a dimension, in millimetres, 0.5 to 20.
    arrow_length: Option<f64>,
    /// `#rrggbb`.
    colour: Option<String>,
    /// Dimension style only: filled, open, open90, oblique or dot.
    arrow: Option<String>,
    /// Dimension style only: the arrowhead's opening in degrees, 5 to 150.
    arrow_angle: Option<f64>,
    /// Dimension style only: `.` or `,` between the whole and the decimals.
    decimal_separator: Option<String>,
}

fn range(name: &str, v: Option<f64>, lo: f64, hi: f64) -> Result<(), CommandError> {
    match v {
        Some(x) if !x.is_finite() || x < lo || x > hi => {
            Err(invalid(format!("`{name}` is {lo} to {hi}.")))
        }
        _ => Ok(()),
    }
}

fn set_style(session: &mut Session, i: SetStyleInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let keys: Vec<&str> = ROLES.iter().map(|(k, _)| *k).collect();
    if !keys.contains(&i.style.as_str()) {
        return Err(invalid(format!("There is no style `{}`.", i.style))
            .with_hint(format!("The styles are: {}.", keys.join(", "))));
    }
    range("line_width", i.line_width, 0.05, 5.0)?;
    range("text_height", i.text_height, 0.5, 50.0)?;
    range("arrow_length", i.arrow_length, 0.5, 20.0)?;
    range("arrow_angle", i.arrow_angle, 5.0, 150.0)?;
    if let Some(t) = &i.line_type
        && !LINE_TYPES.contains(&t.as_str())
    {
        return Err(invalid(format!("There is no line type `{t}`."))
            .with_hint(format!("The line types are: {}.", LINE_TYPES.join(", "))));
    }
    if let Some(c) = &i.colour {
        let ok =
            c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit());
        if !ok {
            return Err(invalid(
                "A colour is written `#rrggbb`, for example #101010.",
            ));
        }
    }
    let dimension_only =
        i.arrow.is_some() || i.arrow_angle.is_some() || i.decimal_separator.is_some();
    if dimension_only && i.style != "dimension" {
        return Err(invalid(
            "The arrowhead and the decimal sign belong to the `dimension` style.",
        ));
    }
    if let Some(a) = &i.arrow
        && !ARROWS.contains(&a.as_str())
    {
        return Err(invalid(format!("There is no arrowhead `{a}`."))
            .with_hint(format!("The arrowheads are: {}.", ARROWS.join(", "))));
    }
    if let Some(s) = &i.decimal_separator
        && s != "."
        && s != ","
    {
        return Err(invalid("The decimal sign is `.` or `,`."));
    }
    let base = d.standard.clone();
    let style = d.styles.entry(i.style.clone()).or_default();
    if let Some(w) = i.line_width {
        style.line_width = w;
    }
    if let Some(h) = i.text_height {
        style.text_height = h;
    }
    if let Some(a) = i.arrow_length {
        style.arrow_size = a / standards::DIMENSION_ARROW;
    }
    if let Some(c) = i.colour {
        style.colour = c.to_lowercase();
    }
    // the pattern follows the width (an ANSI pattern is in millimetres)
    let line_type = i
        .line_type
        .clone()
        .or_else(|| standards::line_type_of(style).map(str::to_owned));
    if let Some(t) = line_type {
        standards::set_line_type(style, &base, &t);
    }
    if let Some(a) = i.arrow {
        style.extra.insert("arrow".into(), json!(a));
    }
    if let Some(a) = i.arrow_angle {
        style.extra.insert("arrow_angle".into(), json!(a));
    }
    if let Some(s) = i.decimal_separator {
        style.extra.insert("decimal_separator".into(), json!(s));
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(
        &b,
        json!({"style": i.style, "styles": standards::styles_json(&b.drawing.styles)}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StyleSaveInput {
    doc: Option<String>,
    /// The style set's name.
    name: String,
    description: Option<String>,
    /// The folder to keep it in. The settings folder's `drawing-styles` when left out.
    folder: Option<String>,
    /// Replace a style set of the same name.
    #[serde(default)]
    overwrite: bool,
}

fn style_save(session: &mut Session, i: StyleSaveInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let name = check_name(&i.name, "style set")?;
    if standards::is_standard(&name) {
        return Err(invalid(format!(
            "`{name}` is the name of a standard: call the style set something else."
        )));
    }
    let d = load(session, &doc)?;
    let dir = folder(i.folder.as_deref(), false);
    let path = dir.join(format!("{}.{STYLE_EXT}", standards::slug(&name)));
    let (sets, _) = style_sets(&dir);
    let taken = sets.iter().any(|(p, s)| s.name == name || *p == path);
    if taken && !i.overwrite {
        return Err(CommandError::new(
            "name_taken",
            format!("There is a style set `{name}` already."),
        )
        .with_hint("Choose another name, or set overwrite: true."));
    }
    let set = StyleSet {
        name: name.clone(),
        description: i.description.unwrap_or_default(),
        base: d.standard.clone(),
        styles: d.styles.clone(),
    };
    write_json(&path, &set.to_json())?;
    set_style_name(session, &doc, &name)?;
    Ok(Output::new(
        json!({"name": name, "base": set.base, "path": path.display().to_string()}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteInput {
    /// The style set's or template's name.
    name: String,
    folder: Option<String>,
}

fn style_delete(_session: &mut Session, i: DeleteInput) -> CommandResult {
    let dir = folder(i.folder.as_deref(), false);
    let (sets, _) = style_sets(&dir);
    let Some((path, _)) = sets.into_iter().find(|(_, s)| s.name == i.name) else {
        return Err(CommandError::new(
            "not_found",
            format!("There is no style set `{}`.", i.name),
        ));
    };
    std::fs::remove_file(&path).map_err(|e| file_error(&path, e))?;
    Ok(Output::new(
        json!({"deleted": i.name, "path": path.display().to_string()}),
    ))
}

// ------------------------------------------------------------------ templates

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TemplateSaveInput {
    doc: Option<String>,
    /// The sheet to make it from, by id or name. The active one when left out.
    sheet: Option<Ref>,
    name: String,
    description: Option<String>,
    /// Take the drawing's Company and Author along. True when left out.
    keep_properties: Option<bool>,
    /// The folder to keep it in. The settings folder's `drawing-templates` when left out.
    folder: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

fn template_save(session: &mut Session, i: TemplateSaveInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let name = check_name(&i.name, "template")?;
    let d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let dir = folder(i.folder.as_deref(), true);
    let path = dir.join(format!("{}.{TEMPLATE_EXT}", standards::slug(&name)));
    let (all, _) = templates(&dir);
    if all.iter().any(|(p, t)| t.name == name || *p == path) && !i.overwrite {
        return Err(CommandError::new(
            "name_taken",
            format!("There is a template `{name}` already."),
        )
        .with_hint("Choose another name, or set overwrite: true."));
    }
    let mut t = Template::of_sheet(
        &d,
        &d.sheets[at],
        &name,
        &style_name(session, &doc),
        i.keep_properties.unwrap_or(true),
    );
    t.description = i.description.unwrap_or_default();
    write_json(&path, &t.to_json())?;
    Ok(Output::new(json!({
        "name": name, "path": path.display().to_string(), "size": t.size,
        "orientation": t.orientation, "standard": t.standard,
        "title_block": t.title_block.as_ref().map(|b| b.fields.len()),
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FolderInput {
    /// The folder of the templates. The settings folder's `drawing-templates` when left out.
    folder: Option<String>,
}

fn template_list(_session: &mut Session, i: FolderInput) -> CommandResult {
    let dir = folder(i.folder.as_deref(), true);
    let (all, bad) = templates(&dir);
    Ok(Output::new(json!({
        "folder": dir.display().to_string(),
        "templates": all.iter().map(|(p, t)| json!({
            "name": t.name, "description": t.description, "size": t.size,
            "orientation": t.orientation, "standard": t.standard, "style_name": t.style_name,
            "border": t.border.is_some(),
            "fields": t.title_block.as_ref().map_or(0, |b| b.fields.len()),
            "properties": props_json(&t.properties),
            "path": p.display().to_string(),
        })).collect::<Vec<_>>(),
        "unreadable": bad,
    })))
}

fn find_template(dir: Option<&str>, name: &str) -> Result<Template, CommandError> {
    let dir = folder(dir, true);
    let (all, _) = templates(&dir);
    let names: Vec<String> = all.iter().map(|(_, t)| t.name.clone()).collect();
    all.into_iter()
        .find(|(_, t)| t.name == name)
        .map(|(_, t)| t)
        .ok_or_else(|| {
            CommandError::new("not_found", format!("There is no template `{name}`.")).with_hint(
                if names.is_empty() {
                    format!("There are no templates in {}.", dir.display())
                } else {
                    format!("The templates are: {}.", names.join(", "))
                },
            )
        })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TemplateApplyInput {
    doc: Option<String>,
    /// The template's name.
    name: String,
    /// The sheet to put it on, by id or name. The active one when left out.
    sheet: Option<Ref>,
    /// Take the template's standard and styles too. True when left out.
    styles: Option<bool>,
    folder: Option<String>,
}

fn template_apply(session: &mut Session, i: TemplateApplyInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let t = find_template(i.folder.as_deref(), &i.name)?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let styles = i.styles.unwrap_or(true);
    t.apply(&mut d, at, styles);
    store(session, &doc, &d)?;
    if styles {
        set_style_name(session, &doc, &t.style_name)?;
    }
    let b = settle(session, &doc, false)?;
    Ok(effect(
        &b,
        json!({"template": t.name, "sheet": b.drawing.sheets[at].id, "standard": b.drawing.standard}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewFromTemplateInput {
    /// The template's name.
    template: String,
    /// The drawing's title.
    title: Option<String>,
    folder: Option<String>,
}

fn new_from_template(session: &mut Session, i: NewFromTemplateInput) -> CommandResult {
    let t = find_template(i.folder.as_deref(), &i.template)?;
    let made = new_drawing(
        session,
        NewInput {
            title: i.title,
            standard: Some(t.standard.clone()),
            size: Some(t.size.clone()),
            orientation: Some(t.orientation.clone()),
        },
    )?;
    let doc = made.value["doc"].as_str().unwrap_or_default().to_owned();
    let mut d = load(session, &doc)?;
    t.apply(&mut d, 0, true);
    store(session, &doc, &d)?;
    set_style_name(session, &doc, &t.style_name)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(
        &b,
        json!({"doc": doc, "kind": "drawing", "template": t.name, "angle": b.drawing.angle()}),
    ))
}

fn template_delete(_session: &mut Session, i: DeleteInput) -> CommandResult {
    let dir = folder(i.folder.as_deref(), true);
    let (all, _) = templates(&dir);
    let Some((path, _)) = all.into_iter().find(|(_, t)| t.name == i.name) else {
        return Err(CommandError::new(
            "not_found",
            format!("There is no template `{}`.", i.name),
        ));
    };
    std::fs::remove_file(&path).map_err(|e| file_error(&path, e))?;
    Ok(Output::new(
        json!({"deleted": i.name, "path": path.display().to_string()}),
    ))
}

// ------------------------------------------------------------------ title blocks

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BlockInput {
    doc: Option<String>,
    /// The title block's name. Made when there is none of that name.
    name: String,
    /// A new block starts as a copy of this one (`Standard` when left out); `empty` starts with
    /// only its outline.
    from: Option<String>,
    /// Millimetres, 10 to 400 wide and 5 to 300 high.
    width: Option<f64>,
    height: Option<f64>,
    /// A line to add: [x0, y0, x1, y1] in the block's millimetres from its bottom left.
    add_line: Option<[f64; 4]>,
    /// The line to take out, by its place in the list (from 0).
    remove_line: Option<usize>,
    /// Put the block on this sheet (by id or name).
    use_on: Option<Ref>,
}

fn block_json(t: &TitleBlock) -> Value {
    t.to_json()
}

fn title_block_set(session: &mut Session, i: BlockInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let name = check_name(&i.name, "title block")?;
    range("width", i.width, 10.0, 400.0)?;
    range("height", i.height, 5.0, 300.0)?;
    let mut d = load(session, &doc)?;
    let made = !d.title_blocks.contains_key(&name);
    if made {
        let from = i.from.as_deref().unwrap_or("Standard");
        let mut t = if from == "empty" {
            let (w, h) = (180.0, 46.0);
            TitleBlock::from_json(&json!({"name": name, "width": w, "height": h,
                "lines": [[0, 0, w, 0], [0, h, w, h], [0, 0, 0, h], [w, 0, w, h]], "fields": []}))
        } else if let Some(t) = d.title_blocks.get(from) {
            t.clone()
        } else if from == "Standard" {
            standard_title_block()
        } else {
            return Err(CommandError::new(
                "not_found",
                format!("There is no title block `{from}` to start from."),
            ));
        };
        t.name = name.clone();
        d.title_blocks.insert(name.clone(), t);
    } else if i.from.is_some() {
        return Err(invalid(format!(
            "There is a title block `{name}` already: `from` is only for a new one."
        )));
    }
    let t = d
        .title_blocks
        .get_mut(&name)
        .ok_or_else(|| invalid("no block"))?;
    // a new width or height moves the outline's right and top edges with it
    let (ow, oh) = (t.width, t.height);
    if let Some(w) = i.width {
        for l in &mut t.lines {
            for x in [0, 2] {
                if (l[x] - ow).abs() < 1e-9 {
                    l[x] = w;
                }
            }
        }
        t.width = w;
    }
    if let Some(h) = i.height {
        for l in &mut t.lines {
            for y in [1, 3] {
                if (l[y] - oh).abs() < 1e-9 {
                    l[y] = h;
                }
            }
        }
        t.height = h;
    }
    if let Some(l) = i.add_line {
        if l.iter().any(|x| !x.is_finite()) {
            return Err(invalid("A line is four numbers."));
        }
        t.lines.push(l.to_vec());
    }
    if let Some(k) = i.remove_line {
        if k >= t.lines.len() {
            return Err(invalid(format!(
                "The block has {} lines: there is no line {k}.",
                t.lines.len()
            )));
        }
        t.lines.remove(k);
    }
    let block = block_json(t);
    if let Some(r) = &i.use_on {
        let at = sheet_index(&d, Some(r))?;
        d.sheets[at].title_block = name.clone();
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"title_block": block, "made": made})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FieldInput {
    doc: Option<String>,
    /// The title block's name.
    block: String,
    /// The field's name, unique in the block. Made when there is none of that name.
    field: String,
    /// `static` (the text as typed), `property` (the text is a property key such as
    /// Model.PartNumber, Drawing.Title, Sheet.Scale or Model.<any property of the model>) or
    /// `prompted` (asked for on each sheet with drawing.set_field; the text is what it shows
    /// until then).
    kind: Option<String>,
    text: Option<String>,
    /// Where the text starts, in the block's millimetres from its bottom left.
    x: Option<f64>,
    y: Option<f64>,
    /// Capital height in millimetres, 0.5 to 50. The drawing's text height when left out.
    height: Option<f64>,
    bold: Option<bool>,
    /// left, centre or right.
    align: Option<String>,
    /// Take the field out.
    #[serde(default)]
    remove: bool,
}

fn title_block_field(session: &mut Session, i: FieldInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let default_height = d.styles.get("text").map_or(3.5, |s| s.text_height);
    let Some(t) = d.title_blocks.get_mut(&i.block) else {
        return Err(CommandError::new(
            "not_found",
            format!("There is no title block `{}`.", i.block),
        )
        .with_hint("Make one with drawing.title_block_set."));
    };
    let at = t.fields.iter().position(|f| f.name == i.field);
    if i.remove {
        let Some(k) = at else {
            return Err(CommandError::new(
                "not_found",
                format!("The block has no field `{}`.", i.field),
            ));
        };
        t.fields.remove(k);
    } else {
        if i.field.trim().is_empty() {
            return Err(invalid("Give the field a name."));
        }
        range("height", i.height, 0.5, 50.0)?;
        for (n, v) in [("x", i.x), ("y", i.y)] {
            if v.is_some_and(|v| !v.is_finite()) {
                return Err(invalid(format!("`{n}` is a number.")));
            }
        }
        if let Some(a) = &i.align
            && !["left", "centre", "right"].contains(&a.as_str())
        {
            return Err(invalid("The alignment is `left`, `centre` or `right`."));
        }
        let mut f = match at {
            Some(k) => t.fields[k].clone(),
            None => TextField::new(&i.field, STATIC, "", 2.0, 2.0, default_height, false),
        };
        if let Some(k) = &i.kind {
            if ![STATIC, PROPERTY, PROMPTED].contains(&k.as_str()) {
                return Err(invalid("A field is `static`, `property` or `prompted`."));
            }
            f.kind = k.clone();
        }
        if let Some(x) = &i.text {
            f.text = x.clone();
        }
        if f.kind == PROPERTY && !standards::bindable(&f.text) {
            return Err(invalid(format!(
                "A field cannot show the property `{}`.",
                f.text
            ))
            .with_hint(
                "Use one of the drawing's keys (Drawing.Title, Sheet.Scale ...) or Model. and the name of a property of the model.",
            ));
        }
        if let Some(x) = i.x {
            f.x = x;
        }
        if let Some(y) = i.y {
            f.y = y;
        }
        if let Some(h) = i.height {
            f.height = h;
        }
        if let Some(b) = i.bold {
            f.bold = b;
        }
        if let Some(a) = i.align {
            f.align = a;
        }
        match at {
            Some(k) => t.fields[k] = f,
            None => t.fields.push(f),
        }
    }
    let block = block_json(t);
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"title_block": block})))
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.standard_list", CommandKind::Read,
        "List the drawing standards (ISO, ANSI, DIN) with what each sets: line widths and types, text heights, arrowheads, the decimal sign and the projection angle; the user's own style sets; and, for a drawing, its standard, styles, title blocks and the property keys a title block field can show with their values on the active sheet.",
        standard_list);
    r.add(MODULE, "drawing.set_standard", CommandKind::Write,
        "Put a standard (ISO, ANSI or DIN) or one of the user's style sets on a drawing: its line widths and types, text heights, arrowheads and decimal sign, and the projection angle (ANSI is third angle). Example: {\"standard\": \"DIN\"}",
        set_standard);
    r.add(MODULE, "drawing.set_style", CommandKind::Write,
        "Change one style of a drawing: the pen width, line type, text height, arrowhead length or colour of visible, hidden, centre, dimension ... lines; for the dimension style also the arrowhead (filled, open, open90, oblique, dot), its opening angle and the decimal sign. Example: {\"style\": \"hidden\", \"line_width\": 0.35, \"line_type\": \"dashed\"}",
        set_style);
    r.add(MODULE, "drawing.style_save", CommandKind::Session,
        "Save the drawing's standard and styles as a style set of the user's, in the settings folder (or `folder`), to put on other drawings with drawing.set_standard. Example: {\"name\": \"Workshop\"}",
        style_save);
    r.mark_writes_files("drawing.style_save");
    r.add(
        MODULE,
        "drawing.style_delete",
        CommandKind::Session,
        "Delete one of the user's style sets (its file).",
        style_delete,
    );
    r.mark_writes_files("drawing.style_delete");
    r.mark_destructive("drawing.style_delete");
    r.add(MODULE, "drawing.template_save", CommandKind::Session,
        "Save a sheet of the drawing as a template: its size and orientation, frame, title block with its fields, the drawing's standard and styles and (unless keep_properties is false) its Company and Author. Example: {\"name\": \"A3 workshop\"}",
        template_save);
    r.mark_writes_files("drawing.template_save");
    r.add(
        MODULE,
        "drawing.template_list",
        CommandKind::Read,
        "List the user's drawing templates (or those in `folder`).",
        template_list,
    );
    r.add(MODULE, "drawing.template_apply", CommandKind::Write,
        "Put a template on a sheet of the drawing: its size, frame and title block, the properties the drawing has left empty and (unless styles is false) its standard and styles. Example: {\"name\": \"A3 workshop\"}",
        template_apply);
    r.add(MODULE, "drawing.new_from_template", CommandKind::Session,
        "Create a drawing from a template and make it the active document. Example: {\"template\": \"A3 workshop\", \"title\": \"Bracket\"}",
        new_from_template);
    r.add(
        MODULE,
        "drawing.template_delete",
        CommandKind::Session,
        "Delete one of the user's drawing templates (its file).",
        template_delete,
    );
    r.mark_writes_files("drawing.template_delete");
    r.mark_destructive("drawing.template_delete");
    r.add(MODULE, "drawing.title_block_set", CommandKind::Write,
        "Make or change a title block of the drawing: a new one starts as a copy of another (`from`, `Standard` by default, or `empty`); set its width and height, add or take out a line, and put it on a sheet with `use_on`. Example: {\"name\": \"Workshop\", \"from\": \"empty\", \"add_line\": [0, 20, 180, 20], \"use_on\": 1}",
        title_block_set);
    r.add(MODULE, "drawing.title_block_field", CommandKind::Write,
        "Add, change or take out a field of a title block: static text, a property it shows (Drawing.Title, Sheet.Scale, Model.Mass or Model.<any property of the model>) or a prompted field filled in per sheet. Example: {\"block\": \"Workshop\", \"field\": \"cost\", \"kind\": \"property\", \"text\": \"Model.Cost\", \"x\": 4, \"y\": 4}",
        title_block_field);
}
