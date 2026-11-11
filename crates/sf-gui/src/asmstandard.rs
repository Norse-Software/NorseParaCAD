//! The dialogs *Change Size* and *Similar Part* of a placed standard part: the sizes (and the
//! similar kinds) are asked of the session with `assembly.standard_sizes` when the component (or
//! the kind) changes, and the fields `size` and `kind` become lists of them. The dialogs
//! themselves are plain specs (`asmspecs`), previewed and sent like every other.

use serde_json::{Value, json};

use crate::featureui::FeatureDialog;
use crate::live::Live;
use crate::shell::Shell;

/// The command both dialogs send.
pub const RESIZE: &str = "assembly.resize_standard";

/// The list a text field chooses from, kept beside the values: `size` from `_sizes`, `kind` from
/// `_kinds`.
pub fn list_key(field: &str) -> Option<&'static str> {
    match field {
        "size" => Some("_sizes"),
        "kind" => Some("_kinds"),
        _ => None,
    }
}

/// What to ask about the part chosen: `component|kind`.
fn asking(d: &FeatureDialog) -> Option<(String, Option<String>)> {
    let occ = d.values.get("component").and_then(Value::as_str)?;
    if occ.is_empty() {
        return None;
    }
    let kind = d
        .values
        .get("kind")
        .and_then(Value::as_str)
        .filter(|k| !k.is_empty())
        .map(str::to_owned);
    Some((occ.to_owned(), kind))
}

/// Ask the sizes again when the component or the kind of the dialog has changed.
pub fn ask(d: &mut FeatureDialog, live: &Live, doc: Option<String>) {
    if d.spec.command != RESIZE {
        return;
    }
    let Some((occ, kind)) = asking(d) else {
        return;
    };
    let key = format!("{occ}|{}", kind.as_deref().unwrap_or(""));
    if d.values.get("_asked_sizes").and_then(Value::as_str) == Some(key.as_str()) {
        return;
    }
    d.values.insert("_asked_sizes".into(), json!(key));
    let mut args = json!({"component": occ});
    if let Some(k) = kind {
        args["kind"] = json!(k);
    }
    if let Some(doc) = doc {
        args["doc"] = json!(doc);
    }
    live.command("assembly.standard_sizes", args);
}

impl Shell {
    /// The answer to `assembly.standard_sizes`: the lists of the dialog. True when it was one.
    pub fn standard_answered(&mut self, name: &str, result: &Value) -> bool {
        if name != "assembly.standard_sizes" {
            return false;
        }
        let Some(d) = self.dialog.as_mut().filter(|d| d.spec.command == RESIZE) else {
            return true;
        };
        if result["ok"] != json!(true) {
            d.values.insert("_sizes".into(), json!([]));
            d.error = result["error"]["message"].as_str().map(str::to_owned);
            return true;
        }
        let r = &result["result"];
        if d.values.get("component").and_then(Value::as_str) != r["component"].as_str() {
            return true;
        }
        d.values.insert("_sizes".into(), r["sizes"].clone());
        let kinds: Vec<Value> = r["similar"]
            .as_array()
            .map(|l| {
                l.iter()
                    .map(|k| {
                        json!({"value": k["kind"],
                               "label": format!("{} {}", k["standard"].as_str().unwrap_or(""),
                                                k["name"].as_str().unwrap_or(""))})
                    })
                    .collect()
            })
            .unwrap_or_default();
        d.values.insert("_kinds".into(), json!(kinds));
        d.values.insert("_now".into(), r["title"].clone());
        true
    }
}
