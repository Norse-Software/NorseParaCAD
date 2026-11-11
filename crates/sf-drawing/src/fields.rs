//! What a title block field can ask for, and the text it shows.

use indexmap::IndexMap;

use crate::layout::scale_text;
use crate::model::{Drawing, PROMPTED, PROPERTY_KEYS, STATIC, Sheet, TextField};

/// The title block property that shows the roughness of the sheet's "all other surfaces" symbol.
pub const REST_ROUGHNESS: &str = "Drawing.RestRoughness";

/// What the caller knows that the drawing does not: where it is saved and what day it is.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// The file's name without its folder, or "" when it has not been saved.
    pub file_name: String,
    /// Today as `YYYY-MM-DD`, for a drawing with no date of its own.
    pub today: String,
}

/// The day it is, as `YYYY-MM-DD` (UTC).
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    civil(i64::try_from(secs / 86_400).unwrap_or(0))
}

/// A day counted from 1970-01-01 as `YYYY-MM-DD`.
pub fn civil(days: i64) -> String {
    // civil date from days since 1970-01-01 (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

impl Context {
    /// The file's name and today's date.
    pub fn now(file_name: &str) -> Context {
        Context {
            file_name: file_name.to_owned(),
            today: today(),
        }
    }

    /// What the drawing is called: its file's name without the extension, else `Drawing1`.
    pub fn title(&self) -> String {
        if self.file_name.is_empty() {
            return "Drawing1".into();
        }
        match self.file_name.rfind('.') {
            Some(i) if i > 0 => self.file_name[..i].to_owned(),
            _ => self.file_name.clone(),
        }
    }
}

/// Everything a title block field can ask for, on this sheet. The `{Model.*}` half is whatever
/// the caller resolved from the sheet's first base view; the rest the drawing knows on its own.
/// What was typed into the sheet's own fields wins over all of it.
pub fn properties_for(
    doc: &Drawing,
    sheet: &Sheet,
    ctx: &Context,
    model: &IndexMap<String, String>,
) -> IndexMap<String, String> {
    let index = doc
        .sheets
        .iter()
        .position(|s| s.id == sheet.id)
        .unwrap_or(0);
    let scale = sheet.base_view().map_or(1.0, |b| doc.view_scale(sheet, b));
    let prop = |k: &str| doc.properties.get(k).cloned().unwrap_or_default();
    let or = |a: String, b: String| if a.is_empty() { b } else { a };

    let mut out: IndexMap<String, String> = IndexMap::new();
    let mut put = |k: &str, v: String| {
        out.insert(k.to_owned(), v);
    };
    put("Drawing.Title", or(prop("Title"), ctx.title()));
    put("Drawing.Author", prop("Author"));
    put("Drawing.Company", prop("Company"));
    put("Drawing.Revision", prop("Revision"));
    put("Drawing.Date", or(prop("Date"), ctx.today.clone()));
    put("Drawing.FileName", ctx.file_name.clone());
    put("Sheet.Name", sheet.name.clone());
    put("Sheet.Number", (index + 1).to_string());
    put("Sheet.Count", doc.sheets.len().to_string());
    put("Sheet.Size", sheet.size.clone());
    put("Sheet.Scale", scale_text(scale));
    put("Sheet.Standard", doc.standard.clone());
    for k in PROPERTY_KEYS {
        out.entry(k.to_owned()).or_default();
    }
    // (only a sheet that has the "all other surfaces" symbol has it: the list of keys is the same
    // for every sheet)
    let rest = crate::symbols::rest_roughness(&sheet.annotations);
    if !rest.is_empty() {
        out.insert(REST_ROUGHNESS.to_owned(), rest);
    }
    for (k, v) in model.iter().chain(sheet.field_values.iter()) {
        if !v.is_empty() {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// The text a field actually shows.
pub fn resolve_field(
    item: &TextField,
    values: &IndexMap<String, String>,
    sheet: Option<&Sheet>,
) -> String {
    if item.kind == STATIC {
        return item.text.clone();
    }
    if item.kind == PROMPTED {
        if let Some(v) = sheet.and_then(|s| s.field_values.get(&item.name)) {
            return v.clone();
        }
        return if item.value.is_empty() {
            item.text.clone()
        } else {
            item.value.clone()
        };
    }
    values.get(&item.text).cloned().unwrap_or_default()
}
