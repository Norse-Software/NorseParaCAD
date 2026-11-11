//! The "More buttons" menu of the ribbon: when a tab is wider than the window (the interface at
//! 200 %), the ribbon scrolls sideways, and a menu in the tab strip lists every button of the tab
//! in a column, inside the window, so none of them is out of reach.

/// Whether the groups of a tab, drawn side by side with these widths, are wider than the room.
pub fn overflows(widths: &[f32], room: f32) -> bool {
    widths.iter().sum::<f32>() > room
}

/// The height the list of buttons may take: what is left of a window `window_height` high under
/// the ribbon, less room for the tab strip and the status line.
pub fn menu_height(window_height: f32) -> f32 {
    (window_height - 160.0).max(120.0)
}
