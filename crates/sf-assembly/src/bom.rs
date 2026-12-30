//! What an assembly is made of, counted up.
//!
//! A parts list and a balloon are two ways of showing the same thing, so both read from here.
//! The list is grouped by the file a component came from, because two occurrences of the same
//! file are two of one part, not two parts. Nothing in here knows about paper.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{Value, json};

use crate::library::key_for;
use crate::model::{Assembly, Occurrence};
use crate::rebuild::label_of;
use crate::variants::{read_variant, variant_key};

/// One line of a parts list: one part, however many times it appears.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Row {
    pub item: i64,
    pub quantity: i64,
    pub part_number: String,
    pub description: String,
    pub material: String,
    pub mass: String,
    /// The file this row counts, tidied, so a balloon can find its row.
    pub key: String,
    pub path: String,
    pub occurrences: Vec<i64>,
    /// The variant of the file's family table this row counts, when it is placed as one.
    pub variant: Option<String>,
}

/// The columns a parts list shows when it is not told, and how wide each is (millimetres at a
/// text height of 3.5).
pub const DEFAULT_COLUMNS: [&str; 5] = ["item", "qty", "part_number", "description", "material"];
pub const DEFAULT_WIDTHS: [(&str, f64); 6] = [
    ("item", 12.0),
    ("qty", 12.0),
    ("part_number", 45.0),
    ("description", 60.0),
    ("material", 32.0),
    ("mass", 20.0),
];

impl Row {
    /// One line of a parts list as a file keeps it, read the way the old program read it.
    pub fn from_json(v: &Value) -> Row {
        let list = v
            .get("occurrences")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|x| crate::model::int(&json!({"x": x}), "x", 0))
                    .collect()
            })
            .unwrap_or_default();
        Row {
            item: crate::model::int(v, "item", 0),
            quantity: crate::model::int(v, "quantity", 1),
            part_number: crate::model::text(v, "part_number", ""),
            description: crate::model::text(v, "description", ""),
            material: crate::model::text(v, "material", ""),
            mass: crate::model::text(v, "mass", ""),
            key: crate::model::text(v, "key", ""),
            path: crate::model::text(v, "path", ""),
            occurrences: list,
            variant: v.get("variant").and_then(Value::as_str).map(str::to_owned),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({"item": self.item, "quantity": self.quantity, "part_number": self.part_number,
               "description": self.description, "material": self.material, "mass": self.mass,
               "key": self.key, "path": self.path, "occurrences": self.occurrences});
        // only when there is one, so a list without variants reads and writes as before
        if let Some(variant) = &self.variant {
            v["variant"] = json!(variant);
        }
        v
    }
}

/// A document's own answer for a property, or the fallback when it has nothing to say. Looked
/// up by several spellings because a part, an assembly and a drawing each grew their
/// properties separately and none of them is wrong.
pub fn property(
    model: Option<&serde_json::Map<String, Value>>,
    name: &str,
    fallback: &str,
) -> String {
    let Some(model) = model else {
        return fallback.to_owned();
    };
    if let Some(props) = model.get("properties").and_then(Value::as_object) {
        let title: String = name
            .split('_')
            .map(|w| {
                let mut c = w.chars();
                c.next().map_or_else(String::new, |f| {
                    f.to_uppercase().collect::<String>() + c.as_str()
                })
            })
            .collect::<Vec<_>>()
            .join(" ");
        let joined = title.replace(' ', "");
        for spelling in [name, title.as_str(), joined.as_str()] {
            if let Some(v) = props.get(spelling) {
                let text = sf_core::params::py_str(v);
                if !text.is_empty() && text != "None" {
                    return text;
                }
            }
        }
    }
    // a document that has the thing itself (a material), unless it is the stand-in
    if name == "material"
        && let Some(v) = model.get("material")
    {
        let text = sf_core::params::py_str(v);
        if !text.is_empty() && text != "Generic" {
            return text;
        }
    }
    fallback.to_owned()
}

fn collect(
    o: &Occurrence,
    base: &Path,
    recurse: bool,
    grouped: &mut HashMap<String, Row>,
    order: &mut Vec<String>,
) {
    let path = if base.as_os_str().is_empty() {
        None
    } else {
        o.reference.resolve(base)
    };
    let variant = crate::variants::variant_of(o);
    if recurse
        && let Some(p) = &path
        && let Ok(doc) = read_variant(p, variant.as_deref())
        && doc.kind == sf_core::model::DocKind::Assembly
    {
        let inner = Assembly::from_model(&doc.model);
        let inner_base = std::path::absolute(p)
            .ok()
            .and_then(|a| a.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        for child in &inner.occurrences {
            if !child.suppressed {
                collect(child, &inner_base, recurse, grouped, order);
            }
        }
        return;
    }

    // two variants of one part file are two parts
    let key = match &path {
        Some(p) => variant_key(&key_for(p), variant.as_deref()),
        None => {
            let own = if o.reference.path.is_empty() {
                label_of(o)
            } else {
                o.reference.path.clone()
            };
            own.to_lowercase()
        }
    };
    if let Some(row) = grouped.get_mut(&key) {
        row.quantity += 1;
        row.occurrences.push(o.id);
        return;
    }
    let stem = |n: &str| match n.rfind('.') {
        Some(i) if i > 0 => n[..i].to_owned(),
        _ => n.to_owned(),
    };
    let mut name = stem(&o.reference.name);
    if name.is_empty() {
        name = label_of(o);
    }
    // an occurrence is named "Side:2": the colon and the number are the instance, not the
    // part, and a parts list counts parts
    if let Some(i) = name.rfind(':') {
        name.truncate(i);
    }
    let doc = path
        .as_ref()
        .and_then(|p| read_variant(p, variant.as_deref()).ok());
    let model = doc.as_ref().map(|d| &d.model);
    order.push(key.clone());
    grouped.insert(
        key.clone(),
        Row {
            quantity: 1,
            part_number: match &variant {
                Some(v) => format!("{} [{v}]", property(model, "part_number", &name)),
                None => property(model, "part_number", &name),
            },
            description: property(model, "description", ""),
            material: property(model, "material", ""),
            key,
            path: path
                .as_ref()
                .map_or_else(String::new, |p| p.display().to_string()),
            occurrences: vec![o.id],
            variant,
            ..Row::default()
        },
    );
}

/// The parts list of an assembly, as rows in item order. With `recurse`, sub-assemblies are
/// opened and the parts inside them counted instead of the sub-assembly itself; left off, a
/// sub-assembly is one line.
pub fn rows_for(asm: &Assembly, base: &Path, recurse: bool) -> Vec<Row> {
    let mut grouped: HashMap<String, Row> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for o in &asm.occurrences {
        if !o.suppressed {
            collect(o, base, recurse, &mut grouped, &mut order);
        }
    }
    order
        .into_iter()
        .enumerate()
        .filter_map(|(i, key)| {
            let mut row = grouped.remove(&key)?;
            row.item = i64::try_from(i).unwrap_or(0) + 1;
            Some(row)
        })
        .collect()
}
