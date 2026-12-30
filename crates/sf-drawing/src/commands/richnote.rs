//! Notes with formatted text and a leader, and general tables: the commands.
//!
//! A formatted note is a note or leader annotation (see [`crate::richnote`]); a table is the
//! same table of words the hole and revision tables are, so it is moved, listed, saved, undone
//! and drawn into every output with them.

use super::markup::{Work, cells, check_widths, place, table_json};
use super::*;
use crate::model::{CUSTOM_TABLE, Table};
use crate::richnote::{self, End, LeaderSpec};
use crate::tables::{detect_delimiter, parse_csv};

#[derive(Deserialize, JsonSchema, Default, Clone)]
#[serde(deny_unknown_fields)]
struct LeaderInput {
    /// What the leader ends in at its tip: `arrow` (the default), `dot` or `none`.
    end: Option<String>,
    /// The bends between the tip and the text, in millimetres from the view's middle. None for a straight leader.
    path: Option<Vec<[f64; 2]>>,
}

fn leader_spec(i: &LeaderInput, old: Option<LeaderSpec>) -> Result<LeaderSpec, CommandError> {
    let mut spec = old.unwrap_or_default();
    if let Some(e) = &i.end {
        spec.end = End::parse(e)
            .ok_or_else(|| invalid(format!("`end` is `arrow`, `dot` or `none`, not `{e}`.")))?;
    }
    if let Some(p) = &i.path {
        for q in p {
            finite2("A point of `path`", *q)?;
        }
        spec.path = p.iter().map(|q| (q[0], q[1])).collect();
    }
    Ok(spec)
}

fn positive(what: &str, v: f64) -> Result<f64, CommandError> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(invalid(format!(
            "`{what}` is a number of millimetres above zero."
        )))
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FormattedNoteInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// The point in millimetres from the view's middle: where the leader's tip is, or where a note without a leader starts from.
    at: [f64; 2],
    /// The words, with tags: `<b>`, `<i>`, `<u>`, `<sup>`, `<sub>`, `<size=4>`, `<frac>1/2</frac>`; `%%c` diameter, `%%d` degree, `%%p` plus-minus; `\n` a new line; `{Name}` a field (`{Material}`, `{Drawing.Title}`, `{Sheet.Scale}` ...).
    text: String,
    /// Where the text starts, from `at`: `[along, across]`. `[0, 8]` when left out.
    offset: Option<[f64; 2]>,
    /// A leader from `at` to the text. A note without one stands at `offset` from `at`.
    leader: Option<LeaderInput>,
    /// The height of a capital, in millimetres. The text style's when left out.
    text_height: Option<f64>,
}

fn check_markup(text: &str) -> Result<(), CommandError> {
    if text.trim().is_empty() {
        return Err(invalid("A note needs `text`."));
    }
    Ok(())
}

fn width_of(n: &Annotation, default_height: f64) -> f64 {
    let h = richnote::height_of(n).unwrap_or(default_height);
    richnote::layout_of(n, h).width
}

fn add_formatted_note(session: &mut Session, i: FormattedNoteInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let vi = view_index(&d.sheets[at], &i.view)?;
    finite2("`at`", i.at)?;
    check_markup(&i.text)?;
    let kind = if i.leader.is_some() { LEADER } else { NOTE };
    let mut n = Annotation::new(kind);
    n.id = d.new_id();
    n.view = d.sheets[at].views[vi].id;
    n.points = vec![i.at.to_vec()];
    n.text = i.text;
    if let Some(o) = i.offset {
        finite2("`offset`", o)?;
        n.offset = o.to_vec();
    }
    n.extra.insert(richnote::RICH.into(), json!(true));
    if let Some(l) = &i.leader {
        richnote::set_leader(&mut n, &leader_spec(l, None)?);
    }
    if let Some(h) = i.text_height {
        n.extra.insert(
            richnote::HEIGHT_KEY.into(),
            json!(positive("text_height", h)?),
        );
    }
    let id = n.id;
    let text_height = d.styles.get("text").map_or(3.5, |s| s.text_height);
    let width = width_of(&n, text_height);
    d.sheets[at].annotations.push(n);
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"annotation": id, "width": width})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetFormattedNoteInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The note or leader, by id.
    annotation: i64,
    text: Option<String>,
    at: Option<[f64; 2]>,
    offset: Option<[f64; 2]>,
    /// Change the leader (a note gets one and becomes a leader).
    leader: Option<LeaderInput>,
    /// Take the leader off: the note stays, with its text where it was.
    remove_leader: Option<bool>,
    text_height: Option<f64>,
}

fn set_formatted_note(session: &mut Session, i: SetFormattedNoteInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let Some(n) = d.sheets[at]
        .annotations
        .iter_mut()
        .find(|a| a.id == i.annotation && (a.kind == NOTE || a.kind == LEADER))
    else {
        return Err(CommandError::new(
            "unknown_annotation",
            format!("There is no note or leader {} on the sheet.", i.annotation),
        )
        .with_hint("List them with drawing.info."));
    };
    if let Some(t) = i.text {
        check_markup(&t)?;
        n.text = t;
        n.extra.insert(richnote::RICH.into(), json!(true));
    }
    if let Some(p) = i.at {
        finite2("`at`", p)?;
        n.points = vec![p.to_vec()];
    }
    if let Some(o) = i.offset {
        finite2("`offset`", o)?;
        n.offset = o.to_vec();
    }
    if let Some(h) = i.text_height {
        n.extra.insert(
            richnote::HEIGHT_KEY.into(),
            json!(positive("text_height", h)?),
        );
    }
    if i.remove_leader == Some(true) {
        n.extra.remove(richnote::LEADER_KEY);
        n.kind = NOTE.into();
    } else if let Some(l) = &i.leader {
        let spec = leader_spec(l, richnote::leader_of(n))?;
        richnote::set_leader(n, &spec);
        n.kind = LEADER.into();
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"annotation": i.annotation})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MeasureTextInput {
    /// The words, as `drawing.add_formatted_note` takes them (fields are not filled in).
    text: String,
    /// The height of a capital in millimetres. 3.5 when left out.
    text_height: Option<f64>,
}

fn measure_text(_session: &mut Session, i: MeasureTextInput) -> CommandResult {
    let h = positive("text_height", i.text_height.unwrap_or(3.5))?;
    let set = crate::richtext::layout(&i.text, h);
    Ok(Output::new(json!({
        "width": set.width,
        "lines": set.baselines.len(),
        "baselines": set.baselines,
        "pieces": set.pieces.iter().map(|p| json!({"text": p.text, "at": [p.x, p.y],
            "height": p.height, "width": p.width, "bold": p.bold, "italic": p.italic})).collect::<Vec<_>>(),
        "rules": set.rules.iter().map(|r| json!({"from": [r.x0, r.y], "to": [r.x1, r.y]})).collect::<Vec<_>>(),
    })))
}

// ------------------------------------------------------------------ tables

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImportCsvInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The comma-separated text itself.
    csv: Option<String>,
    /// Or a file of it (a path in the project).
    path: Option<String>,
    /// The separator: `,`, `;` or a tab. Judged from the first line when left out.
    delimiter: Option<String>,
    /// The first row holds the column headings. True when left out; false makes the headings `Column 1`, `Column 2` ... and hides them.
    header: Option<bool>,
    title: Option<String>,
    /// Where the table goes (see `drawing.add_custom_table`).
    at: Option<[f64; 2]>,
    corner: Option<String>,
    widths: Option<Vec<f64>>,
    row_height: Option<f64>,
    text_height: Option<f64>,
    /// A table already on the sheet (its id), whose headings and rows the CSV replaces. It keeps its place, and its title and heights unless they are given; `at` and `corner` are refused.
    table: Option<i64>,
}

fn import_table_csv(session: &mut Session, i: ImportCsvInput) -> CommandResult {
    let text = match (&i.csv, &i.path) {
        (Some(t), None) => t.clone(),
        (None, Some(p)) => {
            let target = session.resolve_path(p, false)?;
            std::fs::read_to_string(&target)
                .map_err(|e| invalid(format!("Cannot read {}: {e}.", target.display())))?
        }
        _ => {
            return Err(invalid(
                "Give either `csv` (the text) or `path` (a file), not both.",
            ));
        }
    };
    let delimiter = match i.delimiter.as_deref() {
        None => detect_delimiter(&text),
        Some("\\t" | "tab") => '\t',
        Some(s) if s.chars().count() == 1 => s.chars().next().unwrap_or(','),
        Some(_) => return Err(invalid("`delimiter` is one character: `,`, `;` or a tab.")),
    };
    let mut rows = parse_csv(&text, delimiter);
    if rows.is_empty() {
        return Err(invalid("The text holds no rows."));
    }
    let header = i.header.unwrap_or(true);
    let width = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    for r in &mut rows {
        r.resize(width, String::new());
    }
    let columns: Vec<String> = if header {
        rows.remove(0)
    } else {
        (1..=width).map(|n| format!("Column {n}")).collect()
    };
    if let Some(id) = i.table {
        if i.at.is_some() || i.corner.is_some() {
            return Err(invalid(
                "A table that is replaced keeps its place: leave out `at` and `corner`.",
            ));
        }
        let doc = drawing_id(session, i.doc.as_deref())?;
        let mut d = load(session, &doc)?;
        let at = sheet_index(&d, i.sheet.as_ref())?;
        let t = find_table(&mut d, at, id)?;
        if let Some(title) = i.title {
            t.title = title;
        }
        t.heading = header;
        if let Some(h) = i.row_height {
            t.row_height = positive("row_height", h)?;
        }
        if let Some(h) = i.text_height {
            t.text_height = positive("text_height", h)?;
        }
        t.widths = match i.widths {
            Some(ws) => {
                check_widths(&ws, width)?;
                ws
            }
            None => crate::model::fitted_widths(&columns, &rows, t.text_height),
        };
        t.columns = columns;
        t.rows = rows;
        store(session, &doc, &d)?;
        let b = settle(session, &doc, false)?;
        let table = b.drawing.sheets[at]
            .table(id)
            .map_or(Value::Null, table_json);
        return Ok(effect(&b, json!({"table": id, "custom": table})));
    }
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), None)?;
    let mut t = Table::new(CUSTOM_TABLE);
    t.title = i.title.unwrap_or_default();
    t.heading = header;
    if let Some(h) = i.row_height {
        t.row_height = positive("row_height", h)?;
    }
    if let Some(h) = i.text_height {
        t.text_height = positive("text_height", h)?;
    }
    t.widths = match i.widths {
        Some(ws) => {
            check_widths(&ws, width)?;
            ws
        }
        None => crate::model::fitted_widths(&columns, &rows, t.text_height),
    };
    t.columns = columns;
    t.rows = rows;
    let id = place(&mut w, t, i.at, i.corner.as_deref())?;
    let at = w.at;
    w.finish(session, |b| {
        json!({"table": id, "custom": b.drawing.sheets[at].table(id).map_or(Value::Null, table_json)})
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetCellInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The table, by id.
    table: i64,
    /// Which row, counting from 0 under the headings. Left out for a column heading.
    row: Option<usize>,
    column: usize,
    text: String,
}

fn find_table(d: &mut Drawing, at: usize, id: i64) -> Result<&mut Table, CommandError> {
    d.sheets[at]
        .tables
        .iter_mut()
        .find(|t| t.id == id)
        .ok_or_else(|| {
            CommandError::new(
                "unknown_table",
                format!("There is no table {id} on the sheet."),
            )
            .with_hint("List them with drawing.info.")
        })
}

fn set_table_cell(session: &mut Session, i: SetCellInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let t = find_table(&mut d, at, i.table)?;
    if i.column >= t.columns.len() {
        return Err(invalid(format!(
            "The table has {} columns; `column` counts from 0.",
            t.columns.len()
        )));
    }
    match i.row {
        None => t.columns[i.column] = i.text,
        Some(r) if r < t.rows.len() => t.rows[r][i.column] = i.text,
        Some(r) => {
            return Err(invalid(format!(
                "The table has {} rows; `row` counts from 0 (got {r}).",
                t.rows.len()
            )));
        }
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(&b, json!({"table": i.table})))
}

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
enum TableOp {
    AddRow,
    RemoveRow,
    AddColumn,
    RemoveColumn,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TableEditInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    table: i64,
    /// `add_row`, `remove_row`, `add_column` or `remove_column`.
    op: TableOp,
    /// Where the row or column goes (or which goes): counting from 0. The end when left out for an addition.
    index: Option<usize>,
    /// The new row's cells, or the new column's name (`name`) and its cells (`cells`, one for each row).
    cells: Option<Vec<Value>>,
    name: Option<String>,
    /// The new column's width, in millimetres. Fitted to its words when left out.
    width: Option<f64>,
}

fn table_edit(session: &mut Session, i: TableEditInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let t = find_table(&mut d, at, i.table)?;
    let given: Vec<String> = match &i.cells {
        Some(c) => cells(std::slice::from_ref(c), c.len().max(1))?.remove(0),
        None => Vec::new(),
    };
    match i.op {
        TableOp::AddRow => {
            if given.len() > t.columns.len() {
                return Err(invalid(format!(
                    "The row has {} cells and the table {} columns.",
                    given.len(),
                    t.columns.len()
                )));
            }
            let mut row = given;
            row.resize(t.columns.len(), String::new());
            let at_row = i.index.unwrap_or(t.rows.len()).min(t.rows.len());
            t.rows.insert(at_row, row);
        }
        TableOp::RemoveRow => {
            let r = i
                .index
                .ok_or_else(|| invalid("`index` says which row to remove."))?;
            if r >= t.rows.len() {
                return Err(invalid(format!("The table has {} rows.", t.rows.len())));
            }
            t.rows.remove(r);
        }
        TableOp::AddColumn => {
            let name = i
                .name
                .unwrap_or_else(|| format!("Column {}", t.columns.len() + 1));
            let col = i.index.unwrap_or(t.columns.len()).min(t.columns.len());
            let mut column_cells = given;
            column_cells.resize(t.rows.len(), String::new());
            let width = match i.width {
                Some(w) => positive("width", w)?,
                None => crate::model::fitted_widths(
                    std::slice::from_ref(&name),
                    &column_cells
                        .iter()
                        .map(|c| vec![c.clone()])
                        .collect::<Vec<_>>(),
                    t.text_height,
                )[0],
            };
            // (widths kept one for each column)
            t.widths.resize(t.columns.len(), 30.0);
            t.columns.insert(col, name);
            t.widths.insert(col, width);
            for (row, c) in t.rows.iter_mut().zip(column_cells) {
                row.insert(col, c);
            }
        }
        TableOp::RemoveColumn => {
            let c = i
                .index
                .ok_or_else(|| invalid("`index` says which column to remove."))?;
            if t.columns.len() <= 1 {
                return Err(invalid("A table needs at least one column."));
            }
            if c >= t.columns.len() {
                return Err(invalid(format!(
                    "The table has {} columns.",
                    t.columns.len()
                )));
            }
            t.widths.resize(t.columns.len(), 30.0);
            t.columns.remove(c);
            t.widths.remove(c);
            for row in &mut t.rows {
                if c < row.len() {
                    row.remove(c);
                }
            }
        }
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    let table = b.drawing.sheets[at]
        .table(i.table)
        .map_or(Value::Null, table_json);
    Ok(effect(&b, json!({"table": table})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TableOptionsInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    table: i64,
    /// The words of the title row; empty takes the row away.
    title: Option<String>,
    /// Show the column names as a heading row.
    heading: Option<bool>,
    row_height: Option<f64>,
    text_height: Option<f64>,
    /// One width for each column, in millimetres.
    widths: Option<Vec<f64>>,
    /// Make every column as wide as its longest cell (applied after `widths`).
    fit_widths: Option<bool>,
}

fn set_table_options(session: &mut Session, i: TableOptionsInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let t = find_table(&mut d, at, i.table)?;
    if let Some(title) = i.title {
        t.title = title;
    }
    if let Some(h) = i.heading {
        t.heading = h;
    }
    if let Some(h) = i.row_height {
        t.row_height = positive("row_height", h)?;
    }
    if let Some(h) = i.text_height {
        t.text_height = positive("text_height", h)?;
    }
    if let Some(w) = &i.widths {
        check_widths(w, t.columns.len())?;
        t.widths = w.clone();
    }
    if i.fit_widths == Some(true) {
        t.widths = crate::model::fitted_widths(&t.columns, &t.rows, t.text_height);
    }
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    let table = b.drawing.sheets[at]
        .table(i.table)
        .map_or(Value::Null, table_json);
    Ok(effect(&b, json!({"table": table})))
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.add_formatted_note", CommandKind::Write,
        "Write a note with formatted text on a view, with or without a leader. The words take tags: `<b>`, `<i>`, `<u>`, `<sup>`, `<sub>`, `<size=4>` (capitals 4 mm tall), `<frac>1/2</frac>` (a stacked fraction); `%%c` the diameter sign, `%%d` the degree sign, `%%p` plus-minus; `\\n` or a line break starts a new line; `{Material}`, `{Drawing.Title}`, `{Sheet.Scale}` ... are fields filled in from the properties each time the sheet is drawn. A `leader` (end `arrow`, `dot` or `none`, and `path`: bends between the tip and the text) makes a leader. Example: {\"view\": 2, \"at\": [10, 5], \"offset\": [20, 15], \"text\": \"%%c12 <sup>+0.1</sup>\\nMaterial: {Material}\", \"leader\": {\"end\": \"dot\", \"path\": [[10, 15]]}}",
        add_formatted_note);
    r.add(MODULE, "drawing.set_formatted_note", CommandKind::Write,
        "Change a formatted note or a leader: its words, the point it stands on (`at`), where the text starts (`offset`), its leader (`leader`: end and bends; a note given one becomes a leader), `remove_leader`, and the text height.",
        set_formatted_note);
    r.add(MODULE, "drawing.measure_text", CommandKind::Read,
        "Lay out formatted note text and say how wide it is (millimetres), how many lines it has, where each stretch of letters starts and the rules (underlines, fraction bars). Fields are not filled in.",
        measure_text);
    r.add(MODULE, "drawing.import_table_csv", CommandKind::Write,
        "Put a table on the sheet made from comma-separated text (`csv`) or a file of it (`path`): quoted cells may hold the separator, line breaks and doubled quotes; the separator is judged from the first line unless given. The first row is the headings unless `header` is false. Columns are as wide as their longest cell unless `widths` is given.",
        import_table_csv);
    r.add(MODULE, "drawing.set_table_cell", CommandKind::Write,
        "Change the words of one cell of a table: `row` counts from 0 under the headings (left out for a column heading), `column` from 0.",
        set_table_cell);
    r.add(MODULE, "drawing.table_edit", CommandKind::Write,
        "Add or remove a row or a column of a table: `op` is `add_row`, `remove_row`, `add_column` or `remove_column`; `index` says where (the end for an addition); `cells` are the new row's or column's cells and `name` the new column's heading.",
        table_edit);
    r.add(MODULE, "drawing.set_table_options", CommandKind::Write,
        "Change how a table is set: the heading row on or off, the row height, the text height, the column widths, or fit every column to its words.",
        set_table_options);
}
