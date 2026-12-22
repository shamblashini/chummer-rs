//! Searchable drop-down lists.
//!
//! [`Combo`] is a drop-in for `egui::ComboBox`, drawn as the app's drop-down: a list with more than a
//! handful of entries gets a search field at the top that has focus when the
//! list opens, so typing filters it right away and Enter picks the first
//! match. Entries go through [`selectable_value`] and [`selectable_label`],
//! which hide what doesn't match while a list is being filtered and behave
//! exactly like `Ui::selectable_value` / `Ui::selectable_label` elsewhere.

use std::cell::RefCell;
use std::hash::Hash;

use eframe::egui::{
    self, response::Flags, Atoms, Button, Id, InnerResponse, IntoAtoms, Key, Response, Sense, Ui, Widget,
    WidgetText,
};

/// Lists with more entries than this get a search field.
const SEARCH_FROM: usize = 8;

/// The filter of the list being drawn right now.
struct Scope {
    needle: String,
    /// Enter was pressed in the search field: the first match is picked.
    pick_first: bool,
    total: usize,
    shown: usize,
}

thread_local! {
    static SCOPE: RefCell<Option<Scope>> = const { RefCell::new(None) };
}

/// What a list remembers between frames.
#[derive(Clone, Default)]
struct State {
    text: String,
    /// Entries counted the last time the list was open.
    total: usize,
    /// Focus was given to the search field since the list opened.
    focused: bool,
}

/// Drawn as a [`crate::workspace::widgets::dropdown`]: the same frame,
/// caret and height wherever a list is picked from.
pub struct Combo {
    salt: Id,
    text: WidgetText,
    /// The text's colour, when it is not the ordinary one.
    ink: Option<egui::Color32>,
    width: Option<f32>,
    /// The list's height when set with [`Combo::height`].
    height: Option<f32>,
}

impl Combo {
    pub fn from_id_salt(salt: impl Hash) -> Self {
        Combo { salt: Id::new(salt), text: WidgetText::default(), ink: None, width: None, height: None }
    }

    pub fn selected_text(self, text: impl Into<WidgetText>) -> Self {
        Combo { text: text.into(), ..self }
    }

    pub fn ink(self, ink: Option<egui::Color32>) -> Self {
        Combo { ink, ..self }
    }

    pub fn width(self, width: f32) -> Self {
        Combo { width: Some(width), ..self }
    }

    pub fn height(self, height: f32) -> Self {
        Combo { height: Some(height), ..self }
    }

    pub fn show_ui<R>(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> InnerResponse<Option<R>> {
        use crate::workspace::widgets;
        // The list may be as tall as the app window has room above or
        // below the button: a long list in a small window is not squeezed.
        let height = self.height.unwrap_or_else(|| list_height(ui.ctx().content_rect(), ui.cursor()));
        let id = ui.make_persistent_id(self.salt);
        let key = id.with("search");
        let mut state: State = ui.data(|d| d.get_temp(key)).unwrap_or_default();
        let text = self.text.text().to_owned();
        let width = self.width.unwrap_or_else(|| widgets::dropdown_width(ui, None, &text).max(100.0));
        let mut out = None;
        // Clicks inside the list must not close it (the search field);
        // picking an entry closes it instead.
        let response = widgets::dropdown(ui, id, None, "", &text, self.ink, "", egui::vec2(width, widgets::CONTROL_H), |ui| {
            let mut pick_first = false;
            if state.total > SEARCH_FROM || !state.text.is_empty() {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut state.text).hint_text(crate::theme::glyph("🔍")).desired_width(f32::INFINITY),
                );
                if !state.focused {
                    field.request_focus();
                    state.focused = true;
                }
                pick_first = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.separator();
            }
            let scope = Scope { needle: state.text.trim().to_lowercase(), pick_first, total: 0, shown: 0 };
            let outer = SCOPE.with(|s| s.replace(Some(scope)));
            out = Some(egui::ScrollArea::vertical().max_height(height).show(ui, contents).inner);
            let scope = SCOPE.with(|s| s.replace(outer)).expect("combo scope");
            if scope.total > 0 && scope.shown == 0 {
                ui.weak("—");
            }
            state.total = scope.total;
        });
        if out.is_none() {
            state.text.clear();
            state.focused = false;
        }
        ui.data_mut(|d| d.insert_temp(key, state));
        InnerResponse::new(out, response)
    }
}

/// How tall a list opened from a button at `button` may be on `screen`:
/// the larger room above or below it, less the search field and margins.
pub(crate) fn list_height(screen: egui::Rect, button: egui::Rect) -> f32 {
    const MARGIN: f32 = 16.0;
    const BUTTON: f32 = 24.0;
    const SEARCH: f32 = 40.0;
    let below = screen.bottom() - button.top() - BUTTON - MARGIN;
    let above = button.top() - screen.top() - MARGIN;
    (below.max(above) - SEARCH).max(120.0)
}

/// `Ui::selectable_label` that takes part in the surrounding [`Combo`]'s search.
pub fn selectable_label<'a>(ui: &mut Ui, checked: bool, text: impl IntoAtoms<'a>) -> Response {
    let atoms = Atoms::new(text);
    let first = match SCOPE.with(|s| filter(s.borrow_mut().as_mut(), &atoms)) {
        Visible::Hidden => return ui.interact(egui::Rect::NOTHING, ui.next_auto_id(), Sense::hover()),
        Visible::Shown { first } => first,
    };
    let mut response = Button::selectable(checked, atoms).ui(ui);
    let picked_by_enter = first && SCOPE.with(|s| s.borrow().as_ref().is_some_and(|s| s.pick_first));
    if picked_by_enter {
        response.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
    }
    if response.clicked() && SCOPE.with(|s| s.borrow().is_some()) {
        ui.close();
    }
    response
}

/// `Ui::selectable_value` that takes part in the surrounding [`Combo`]'s search.
pub fn selectable_value<'a, V: PartialEq>(ui: &mut Ui, current: &mut V, value: V, text: impl IntoAtoms<'a>) -> Response {
    let mut response = selectable_label(ui, *current == value, text);
    if response.clicked() && *current != value {
        *current = value;
        response.mark_changed();
    }
    response
}

enum Visible {
    Hidden,
    Shown { first: bool },
}

fn filter(scope: Option<&mut Scope>, atoms: &Atoms) -> Visible {
    let Some(scope) = scope else { return Visible::Shown { first: false } };
    scope.total += 1;
    if !scope.needle.is_empty() {
        let text = atoms.text().unwrap_or_default().to_lowercase();
        if !matches(&text, &scope.needle) {
            return Visible::Hidden;
        }
    }
    scope.shown += 1;
    Visible::Shown { first: scope.shown == 1 }
}

/// Every word of the search appears in the entry, in any order, case
/// ignored; a word of 3 letters or more also matches the initials of
/// words in a row ("rcc": Rigger Command Consoles).
pub(crate) fn matches(text: &str, needle: &str) -> bool {
    let text = text.to_lowercase();
    let mut initials: Option<String> = None;
    needle.to_lowercase().split_whitespace().all(|w| {
        text.contains(w)
            || (w.chars().count() >= 3 && initials.get_or_insert_with(|| text.split(|c: char| !c.is_alphanumeric()).filter_map(|x| x.chars().next()).collect()).contains(w))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_ignores_case_and_takes_initials() {
        assert!(matches("Rigger Command Consoles", "rigger"));
        assert!(matches("Rigger Command Consoles", "RCC"));
        assert!(matches("Maersk Spider Rigger Command Consoles SR5", "rcc spider"));
        assert!(!matches("Rigger Command Consoles", "rc x"));
        assert!(!matches("Commlinks", "rcc"));
        // Short words are not initials.
        assert!(!matches("Rigger Command", "rc"));
    }

    #[test]
    fn list_uses_the_room_of_the_app_window() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 650.0));
        // Near the top: the room below.
        let h = list_height(screen, egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(200.0, 20.0)));
        assert!(h > 400.0 && h < 650.0 - 100.0, "{h}");
        // Near the bottom: the room above.
        let h = list_height(screen, egui::Rect::from_min_size(egui::pos2(100.0, 600.0), egui::vec2(200.0, 20.0)));
        assert!(h > 500.0 && h < 600.0, "{h}");
        // Never below a usable minimum.
        assert_eq!(list_height(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 100.0)), egui::Rect::from_min_size(egui::pos2(0.0, 40.0), egui::vec2(10.0, 10.0))), 120.0);
    }

    #[test]
    fn words_in_any_order() {
        assert!(matches("ares predator v", "pred ares"));
        assert!(matches("ares predator v", ""));
        assert!(!matches("ares predator v", "colt"));
    }

    #[test]
    fn counts_and_hides() {
        let mut scope = Scope { needle: "pre".into(), pick_first: false, total: 0, shown: 0 };
        assert!(matches!(filter(Some(&mut scope), &Atoms::new("Colt America")), Visible::Hidden));
        assert!(matches!(filter(Some(&mut scope), &Atoms::new("Ares Predator")), Visible::Shown { first: true }));
        assert!(matches!(filter(Some(&mut scope), &Atoms::new("Predator II")), Visible::Shown { first: false }));
        assert_eq!((scope.total, scope.shown), (3, 2));
        assert!(matches!(filter(None, &Atoms::new("x")), Visible::Shown { first: false }));
    }

    /// Drives a real list headlessly: open it, type, press Enter.
    #[test]
    fn open_type_enter() {
        use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
        let ctx = egui::Context::default();
        let names: Vec<String> = (0..20).map(|i| format!("Item {i}")).collect();
        let mut current = String::new();
        let mut button = egui::Rect::NOTHING;
        let frame = |events: Vec<Event>, current: &mut String, button: &mut egui::Rect| -> Vec<String> {
            let mut shown = Vec::new();
            let input = RawInput { events, screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = Combo::from_id_salt("t").selected_text(current.clone()).show_ui(ui, |ui| {
                        for n in &names {
                            if selectable_value(ui, current, n.clone(), n).rect.is_positive() {
                                shown.push(n.clone());
                            }
                        }
                    });
                    *button = r.response.rect;
                });
            });
            shown
        };
        frame(vec![], &mut current, &mut button);
        let c = button.center();
        let click = |pressed| Event::PointerButton { pos: c, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(vec![Event::PointerMoved(c), click(true)], &mut current, &mut button);
        frame(vec![click(false)], &mut current, &mut button);
        // The first open frame counts the entries; the search field appears next.
        assert_eq!(frame(vec![], &mut current, &mut button).len(), 20);
        frame(vec![], &mut current, &mut button);
        let shown = frame(vec![Event::Text("item 1".into())], &mut current, &mut button);
        let shown = if shown.len() == 20 { frame(vec![], &mut current, &mut button) } else { shown };
        assert_eq!(shown.first().map(String::as_str), Some("Item 1"));
        assert_eq!(shown.len(), 11, "Item 1 and Item 10-19: {shown:?}");
        let enter = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        frame(vec![enter(true), enter(false)], &mut current, &mut button);
        frame(vec![], &mut current, &mut button);
        assert_eq!(current, "Item 1");
        assert!(frame(vec![], &mut current, &mut button).is_empty(), "list closed");
    }
}
