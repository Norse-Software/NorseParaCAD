//! A sketch in space (3D sketch): points with x, y and z and curves between them, solved by the
//! solver of `sf_sketch::space`. It makes no body; a sweep, a surface sweep or a pattern along a
//! path can follow its curves.

use std::collections::HashMap;

use serde_json::Value;
use sf_sketch::SpaceSketch;

use super::Header;
use crate::context::BuildContext;
use crate::error::Built;
use crate::fields::Fields;

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let data = f
        .get("space")
        .cloned()
        .unwrap_or_else(|| Value::Object(Default::default()));
    let mut sketch = SpaceSketch::from_json(&data)
        .map_err(|e| crate::FeatureError(format!("{}: {e}", head.name)))?;
    sketch.solve(&ctx.scope, &HashMap::new());
    ctx.space_sketches.insert(head.id, sketch);
    Ok(())
}
