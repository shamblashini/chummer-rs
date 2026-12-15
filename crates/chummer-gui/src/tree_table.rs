//! What one row of an item tree shows (the Workspace's item lists build
//! their rows from it).

/// What one row shows.
#[derive(Default)]
pub struct RowView {
    /// Cell texts, one per header. Group rows use only the first.
    pub cells: Vec<String>,
    /// Whether clicking the row selects it (items the editor handles).
    pub clickable: bool,
    /// Hover text for the first cell (item notes).
    pub hover: String,
    /// A creation problem with this item: (message, is an error), shown
    /// as a warning mark before the name.
    pub warning: Option<(String, bool)>,
}
