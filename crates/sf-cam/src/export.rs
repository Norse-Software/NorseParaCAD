//! The toolpath as DXF: the offset centrelines and nothing else.
//!
//! The geometry is already compensated, already in millimetres and already in the XY plane, so
//! this is a straight transcription. Entities come in cutting order (holes before the outline
//! that frees the part), because entity order is the only sequencing a DXF carries.

use sf_dxf::{DxfDocument, write_edge};
use sf_sketch::Plane;

use crate::toolpath::ToolpathReport;

/// The cuts of a toolpath as a document.
pub fn toolpath_document(report: &ToolpathReport) -> Result<DxfDocument, String> {
    let plane = Plane::xy();
    let mut document = DxfDocument::new();
    let mut cuts = report.cuts();
    cuts.sort_by_key(|c| c.order);
    for cut in cuts {
        let layer = if cut.outer { "CUT_OUTER" } else { "CUT_INNER" };
        for edge in cut.edges() {
            write_edge(&mut document, &edge, &plane, layer);
        }
    }
    if document.is_empty() {
        return Err("this toolpath produced no curves to export".to_owned());
    }
    Ok(document)
}

/// Write the toolpath out, refusing a nest that is not sound.
///
/// A sheet with a failed cut would export as the cuts that *did* work, which on the machine looks
/// like a part that was never freed from the stock. Better to refuse and say which one, unless
/// the operator has deliberately asked for the rest anyway (`force`).
pub fn export_document(report: &ToolpathReport, force: bool) -> Result<DxfDocument, String> {
    if report.cuts().is_empty() {
        return Err(
            "there is no toolpath to export - lay out at least one part that generates a cut"
                .to_owned(),
        );
    }
    if !force && !report.errors.is_empty() {
        let shown: Vec<&str> = report.errors.iter().take(6).map(String::as_str).collect();
        return Err(format!(
            "{} cut(s) could not be generated, so this nest is incomplete:\n\n  {}",
            report.errors.len(),
            shown.join("\n  ")
        ));
    }
    toolpath_document(report)
}
