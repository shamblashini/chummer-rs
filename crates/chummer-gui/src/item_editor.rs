//! The selected item: what the item editor (the Workspace inspector,
//! `workspace/inspector.rs`) asks of its caller.

/// What the editor asks of its caller this frame.
#[derive(Debug, Default)]
pub struct EditorResult {
    /// The character changed: recompute the sheet.
    pub changed: bool,
    /// Open the add dialog for kind `tag` with this parent guid preset.
    pub add_child: Option<(String, String)>,
    /// Show this item (a child clicked in the list) instead.
    pub select: Option<String>,
    /// The item is gone (sold, deleted, or no longer on the character).
    pub removed: bool,
    /// A message for the status bar: (text, is error).
    pub status: Option<(String, bool)>,
    /// "Buy ammunition…" was clicked in its details.
    pub buy_ammo: Option<crate::play_ui::BuyAmmo>,
}

/// Marks an item as selected in `CharacterView::item_editor`; the
/// Workspace inspector keeps the editor's state (`WsItemEditor`).
pub struct ItemEditor;
