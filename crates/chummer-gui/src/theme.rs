//! Look of the GUI: the Workspace layout (`crate::workspace`) in a dark
//! and a light theme whose colours come from the chummer-rs logo
//! (#151515, #738FFF, #B3C2FF); see [`WsPalette`].
//!
//! The active [`Theme`] lives in the egui context (see [`apply`]); widgets
//! read their colours with [`palette`] (or [`ws`] for Workspace roles) or
//! the small helpers ([`accent`], [`warn`], ...) so switching themes
//! recolours everything. The choice is kept in
//! `gui.ini` in the config root (see [`Appearance`], [`config_path`]).

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeKind {
    #[default]
    Dark,
    Light,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 2] = [ThemeKind::Dark, ThemeKind::Light];

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeKind::Dark => "dark",
            ThemeKind::Light => "light",
        }
    }

    /// `dark` or `light` (also `workspace-dark`, `workspace-light`).
    pub fn parse(s: &str) -> Option<ThemeKind> {
        let s = s.trim();
        let s = s.strip_prefix("workspace-").unwrap_or(s);
        ThemeKind::ALL.into_iter().find(|k| k.as_str().eq_ignore_ascii_case(s))
    }

    /// Menu label (English; goes through `lang.tr`).
    pub fn label(self) -> &'static str {
        match self {
            ThemeKind::Dark => "Dark",
            ThemeKind::Light => "Light",
        }
    }
}

/// The saved look: the theme. gui.ini keeps it as `workspace=` (dark or
/// light); `layout=` and `theme=` lines from older versions (which also
/// had a Classic layout) are ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Appearance {
    pub kind: ThemeKind,
}

impl Appearance {
    /// The theme in use.
    pub fn kind(&self) -> ThemeKind {
        self.kind
    }

    pub fn with_kind(mut self, kind: ThemeKind) -> Appearance {
        self.kind = kind;
        self
    }

    /// The appearance saved in a gui.ini text; dark without a valid
    /// `workspace=` line.
    pub fn from_config(text: &str) -> Appearance {
        Appearance { kind: config_get(text, "workspace").and_then(|v| ThemeKind::parse(&v)).unwrap_or_default() }
    }

    /// `text` with this appearance's line set; other lines are kept.
    pub fn to_config(self, text: &str) -> String {
        config_set(text, "workspace", self.kind.as_str())
    }
}

/// Colour roles. Text roles (`text`, `weak`, `accent`, `warning`,
/// `physical`, `stun`, `good`, `bad`) stay readable (4.5:1) on `panel`,
/// `window` and `field`; see the contrast test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Panels and tab pages.
    pub panel: Color32,
    /// Windows, menus and pop-ups.
    pub window: Color32,
    /// Text fields and other "sunken" backgrounds.
    pub field: Color32,
    /// Button faces.
    pub surface: Color32,
    pub surface_hover: Color32,
    pub surface_active: Color32,
    /// Frame and separator lines.
    pub stroke: Color32,
    /// Hovered or focused widget outlines.
    pub stroke_focus: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    /// Text drawn on an `accent` fill.
    pub on_accent: Color32,
    /// Fill of the main action of a form ([`primary_button`]); `accent`
    /// is for text.
    pub primary: Color32,
    /// Text drawn on a `primary` fill.
    pub on_primary: Color32,
    pub selection: Color32,
    pub selection_text: Color32,
    /// Alternate table rows.
    pub stripe: Color32,
    pub physical: Color32,
    pub stun: Color32,
    pub edge: Color32,
    pub matrix: Color32,
    pub warning: Color32,
    pub good: Color32,
    pub bad: Color32,
}

/// The Workspace roles, named as in the mockups. Text roles (`text`,
/// `muted`, `accent`, `physical`, `stun`, `warning`, `error`) stay readable
/// (4.5:1) on `ground`, `chrome`, `raised` and `well`; see the contrast
/// test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WsPalette {
    /// The page behind the content.
    pub ground: Color32,
    /// Top bar, sidebar, inspector and status bar.
    pub chrome: Color32,
    /// Cards, buttons, menus and dialogs.
    pub raised: Color32,
    /// Inputs and other sunken fields.
    pub well: Color32,
    /// Selected rows and the current sidebar entry.
    pub selection: Color32,
    /// Lines between areas and around cards.
    pub divider: Color32,
    /// Borders of inputs, toggles and empty boxes.
    pub control: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Filled buttons, the current-entry bar, filled Edge boxes.
    pub primary: Color32,
    pub on_primary: Color32,
    /// Accent text (values, links, the sync state).
    pub accent: Color32,
    pub physical: Color32,
    pub stun: Color32,
    pub warning: Color32,
    pub error: Color32,
    /// A test passed (roll verdicts): never the primary colour, which
    /// marks hits and selection.
    pub success: Color32,
    /// Text on a filled badge or damage box.
    pub on_badge: Color32,
    /// Hovered rows and buttons.
    pub hover: Color32,
}

impl WsPalette {
    pub const DARK: WsPalette = WsPalette {
        ground: hex(0x1A1C22),
        chrome: hex(0x15161B),
        raised: hex(0x21242C),
        well: hex(0x101115),
        selection: hex(0x252C48),
        divider: hex(0x2D313C),
        control: hex(0x4A5065),
        text: hex(0xECEEF6),
        muted: hex(0xA3A9BD),
        primary: hex(0x738FFF),
        on_primary: hex(0x0F1220),
        accent: hex(0xB3C2FF),
        physical: hex(0xF2727C),
        stun: hex(0x5FCFDC),
        warning: hex(0xE8B55C),
        success: hex(0x7FD1A8),
        error: hex(0xFF7B84),
        on_badge: hex(0x121318),
        hover: hex(0x262A34),
    };

    /// The light mockup (A-light); physical, stun and warning text is a
    /// shade darker than drawn there so it reaches 4.5:1 on every
    /// background.
    pub const LIGHT: WsPalette = WsPalette {
        ground: hex(0xF6F7FB),
        chrome: hex(0xEEF0F6),
        raised: hex(0xFFFFFF),
        well: hex(0xFFFFFF),
        selection: hex(0xE3E8FF),
        divider: hex(0xD7DBE7),
        control: hex(0xA9B0C3),
        text: hex(0x16171D),
        muted: hex(0x535A6E),
        primary: hex(0x738FFF),
        on_primary: hex(0x0F1220),
        accent: hex(0x3A54CF),
        physical: hex(0xC8303F),
        stun: hex(0x097783),
        warning: hex(0x8F5B00),
        success: hex(0x1E7A4C),
        error: hex(0xC42B3A),
        on_badge: hex(0xFFFFFF),
        hover: hex(0xE6E9F2),
    };

}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub kind: ThemeKind,
    pub palette: Palette,
    /// Workspace roles.
    pub ws: WsPalette,
    /// Corner radius of buttons, fields and condition boxes.
    pub widget_radius: u8,
    /// Corner radius of windows, menus and group frames.
    pub frame_radius: u8,
    pub item_spacing: egui::Vec2,
    pub button_padding: egui::Vec2,
    pub stroke_width: f32,
    /// Body text size; headings and small text derive from it.
    pub body_size: f32,
    pub heading_size: f32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

impl Theme {
    pub fn of(kind: ThemeKind) -> Theme {
        Theme::workspace(kind == ThemeKind::Light)
    }

    /// The Workspace layout's theme (from the owner's approved mockups):
    /// compact (13px body, 26px controls), IBM Plex, 5px corners.
    pub fn workspace(light: bool) -> Theme {
        let w = if light { WsPalette::LIGHT } else { WsPalette::DARK };
        Theme {
            kind: if light { ThemeKind::Light } else { ThemeKind::Dark },
            palette: Palette {
                panel: w.ground,
                window: w.raised,
                field: w.well,
                surface: w.raised,
                surface_hover: w.hover,
                surface_active: w.selection,
                stroke: w.divider,
                stroke_focus: w.primary,
                text: w.text,
                weak: w.muted,
                accent: w.accent,
                on_accent: w.ground,
                primary: w.primary,
                on_primary: w.on_primary,
                selection: w.selection,
                selection_text: w.accent,
                stripe: if light { hex(0xF0F2F8) } else { hex(0x1E2027) },
                physical: w.physical,
                stun: w.stun,
                edge: w.primary,
                matrix: if light { hex(0x1E7A4C) } else { hex(0x7FD1A8) },
                warning: w.warning,
                good: if light { hex(0x1E7A4C) } else { hex(0x7FD1A8) },
                bad: w.error,
            },
            ws: w,
            widget_radius: 5,
            frame_radius: 7,
            item_spacing: egui::vec2(6.0, 4.0),
            button_padding: egui::vec2(10.0, 3.0),
            stroke_width: 1.0,
            body_size: 13.0,
            heading_size: 17.0,
        }
    }

    pub fn dark(&self) -> bool {
        self.kind == ThemeKind::Dark
    }

    pub fn visuals(&self) -> egui::Visuals {
        let p = &self.palette;
        let mut v = if self.dark() { egui::Visuals::dark() } else { egui::Visuals::light() };
        let ws = &self.ws;
        let wr = CornerRadius::same(self.widget_radius);
        let sw = self.stroke_width;
        v.override_text_color = None;
        // Disabled widgets stay readable (egui's 0.5 makes muted text
        // nearly invisible on the dark ground); they are told apart by
        // their muted ink and flat look.
        v.disabled_alpha = 0.7;
        v.weak_text_color = Some(p.weak);
        v.hyperlink_color = p.accent;
        v.faint_bg_color = p.stripe;
        v.extreme_bg_color = p.field;
        v.text_edit_bg_color = Some(p.field);
        v.code_bg_color = p.field;
        v.warn_fg_color = p.warning;
        v.error_fg_color = p.bad;
        v.panel_fill = p.panel;
        v.window_fill = p.window;
        // Windows, inputs, toggles and buttons have the stronger `control`
        // border of the mockups; dividers stay `divider`.
        v.window_stroke = Stroke::new(sw, ws.control);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(self.widget_radius + 1);
        let shadow = |y: i8, blur: u8, alpha: u8| egui::epaint::Shadow { offset: [0, y], blur, spread: 0, color: Color32::from_black_alpha(alpha) };
        v.window_shadow = if self.dark() { shadow(12, 32, 115) } else { shadow(8, 24, 40) };
        v.popup_shadow = if self.dark() { shadow(6, 16, 90) } else { shadow(4, 12, 32) };
        v.selection.bg_fill = p.selection;
        v.selection.stroke = Stroke::new(sw, p.selection_text);
        v.striped = false;
        v.indent_has_left_vline = false;
        v.slider_trailing_fill = true;

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = p.panel;
        w.noninteractive.weak_bg_fill = p.panel;
        w.noninteractive.bg_stroke = Stroke::new(sw, p.stroke);
        w.noninteractive.fg_stroke = Stroke::new(sw, p.text);
        w.noninteractive.corner_radius = wr;
        // bg_fill is the inside of check boxes, sliders and drag values.
        w.inactive.bg_fill = p.field;
        w.inactive.weak_bg_fill = p.surface;
        w.inactive.bg_stroke = Stroke::new(sw, ws.control);
        w.inactive.fg_stroke = Stroke::new(sw, p.text);
        w.inactive.corner_radius = wr;
        w.inactive.expansion = 0.0;
        w.hovered.bg_fill = p.surface_hover;
        w.hovered.weak_bg_fill = p.surface_hover;
        w.hovered.bg_stroke = Stroke::new(sw, p.stroke_focus);
        w.hovered.fg_stroke = Stroke::new(sw, p.text);
        w.hovered.corner_radius = wr;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = p.surface_active;
        w.active.weak_bg_fill = p.surface_active;
        w.active.bg_stroke = Stroke::new(sw, p.stroke_focus);
        w.active.fg_stroke = Stroke::new(sw, p.text);
        w.active.corner_radius = wr;
        w.active.expansion = 0.0;
        w.open.bg_fill = p.field;
        w.open.weak_bg_fill = p.surface;
        w.open.bg_stroke = Stroke::new(sw, p.stroke_focus);
        w.open.fg_stroke = Stroke::new(sw, p.text);
        w.open.corner_radius = wr;
        v
    }

    pub fn style(&self) -> egui::Style {
        let mut s = egui::Style { visuals: self.visuals(), ..Default::default() };
        s.spacing.item_spacing = self.item_spacing;
        s.spacing.button_padding = self.button_padding;
        s.spacing.interact_size.y = 26.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.window_margin = egui::Margin::same(10);
        s.spacing.indent = 16.0;
        let body = self.body_size;
        let small = body - 1.5;
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(small)),
            (TextStyle::Body, FontId::proportional(body)),
            (TextStyle::Button, FontId::proportional(body)),
            (TextStyle::Monospace, FontId::monospace(body)),
            (TextStyle::Heading, FontId::new(self.heading_size, FontFamily::Name(BOLD.into()))),
        ]
        .into();
        s
    }

    /// Bundled fonts in front of egui's defaults, which stay as fallbacks
    /// for symbols (➕ 🗑 🎲 ...) and scripts our fonts lack.
    pub fn fonts(&self) -> FontDefinitions {
        let mut f = FontDefinitions::default();
        let mut add = |name: &str, bytes: &'static [u8]| {
            f.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        };
        add("IBM Plex Sans", include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"));
        add("IBM Plex Sans SemiBold", include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf"));
        add("IBM Plex Mono", include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"));
        let (regular, bold, mono) = ("IBM Plex Sans", "IBM Plex Sans SemiBold", "IBM Plex Mono");
        let defaults = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        f.families.entry(FontFamily::Proportional).or_default().insert(0, regular.to_owned());
        f.families.entry(FontFamily::Monospace).or_default().insert(0, mono.to_owned());
        let mut b = vec![bold.to_owned(), regular.to_owned()];
        b.extend(defaults);
        f.families.insert(FontFamily::Name(BOLD.into()), b);
        // Phosphor icons (`crate::workspace::icons`) right after the text
        // font, ahead of egui's emoji fonts.
        f.font_data.insert(PHOSPHOR.to_owned(), Arc::new(egui_phosphor::Variant::Regular.font_data()));
        for family in [FontFamily::Proportional, FontFamily::Name(BOLD.into())] {
            let list = f.families.entry(family).or_default();
            let i = 1.min(list.len());
            list.insert(i, PHOSPHOR.to_owned());
        }
        f
    }
}

/// Font family name of the bold/semibold face (headings, [`strong`]).
pub const BOLD: &str = "bold";

/// Font data name of the Phosphor icon font.
pub const PHOSPHOR: &str = "phosphor";

fn theme_id() -> egui::Id {
    egui::Id::new("chummer-rs-theme")
}

/// The Phosphor icon for an emoji named in shared views (the Workspace
/// uses no emoji).
pub fn glyph(emoji: &'static str) -> &'static str {
    phosphor_for(emoji)
}

/// The Phosphor icon standing in for an emoji (the emoji when none does).
fn phosphor_for(emoji: &'static str) -> &'static str {
    use egui_phosphor::regular as ph;
    match emoji {
        "➕" => ph::PLUS,
        "ℹ" => ph::INFO,
        "🗑" => ph::TRASH,
        "📖" => ph::BOOK_OPEN,
        "🎲" => ph::DICE_FIVE,
        "✖" => ph::X,
        "✨" => ph::SPARKLE,
        "📂" => ph::FOLDER_OPEN,
        "📝" => ph::NOTE_PENCIL,
        "🔍" => ph::MAGNIFYING_GLASS,
        "💾" => ph::FLOPPY_DISK,
        "⟲" => ph::ARROW_COUNTER_CLOCKWISE,
        "⟳" => ph::ARROWS_CLOCKWISE,
        "✏" => ph::PENCIL_SIMPLE,
        "🔗" => ph::LINK,
        "📎" => ph::PAPERCLIP,
        "📁" => ph::FOLDER,
        "🔥" => ph::FIRE,
        "🧪" => ph::FLASK,
        "☰" => ph::DOTS_SIX_VERTICAL,
        "⚠" => ph::WARNING,
        "✔" => ph::CHECK,
        "🎭" => ph::MASK_HAPPY,
        other => other,
    }
}

/// Make `theme` the active one: style for both egui themes (so a system
/// light/dark switch changes nothing), fonts, and the copy in ctx data.
pub fn apply(ctx: &egui::Context, theme: &Theme) {
    ctx.set_theme(if theme.dark() { egui::Theme::Dark } else { egui::Theme::Light });
    let style = Arc::new(theme.style());
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
    ctx.set_fonts(theme.fonts());
    ctx.data_mut(|d| d.insert_temp(theme_id(), *theme));
}

/// The active theme (dark before [`apply`] ran).
pub fn current(ctx: &egui::Context) -> Theme {
    ctx.data(|d| d.get_temp(theme_id())).unwrap_or_else(|| Theme::workspace(false))
}

pub fn palette(ui: &egui::Ui) -> Palette {
    current(ui.ctx()).palette
}

/// The Workspace roles of the active theme.
pub fn ws(ui: &egui::Ui) -> WsPalette {
    current(ui.ctx()).ws
}

pub fn accent(ui: &egui::Ui) -> Color32 {
    palette(ui).accent
}

pub fn warn(ui: &egui::Ui) -> Color32 {
    palette(ui).warning
}

/// Bold text in the theme's bold face.
pub fn strong(ui: &egui::Ui, text: impl Into<String>) -> egui::RichText {
    let size = current(ui.ctx()).body_size;
    egui::RichText::new(text).font(FontId::new(size, FontFamily::Name(BOLD.into())))
}

/// The main action of a form ("Finish creation", "Create character"):
/// an accent-filled button.
pub fn primary_button(ui: &egui::Ui, text: impl Into<String>) -> egui::Button<'static> {
    let p = current(ui.ctx()).palette;
    egui::Button::new(strong(ui, text).color(p.on_primary)).fill(p.primary).stroke(Stroke::new(1.0_f32, p.primary))
}

/// [`primary_button`] when `enabled`; otherwise a plain button, so the
/// disabled main action keeps readable text instead of a faded fill.
pub fn primary_button_enabled(ui: &mut egui::Ui, enabled: bool, text: impl Into<String>) -> egui::Response {
    if enabled {
        let b = primary_button(ui, text);
        ui.add(b)
    } else {
        ui.add_enabled(false, egui::Button::new(strong(ui, text)))
    }
}

/// A dice pool as a clickable chip.
pub fn pool_chip(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    let p = current(ui.ctx()).palette;
    let b = egui::Button::new(egui::RichText::new(text).monospace().color(p.accent))
        .fill(p.selection)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(3))
        .min_size(egui::vec2(30.0, 0.0));
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(6.0, 1.0);
        ui.add(b)
    })
    .inner
}

/// Extra marks on a tab: an issue badge, and with guided creation its
/// checklist mark when it has no badge (`Some(true)` done, `Some(false)`
/// not visited yet).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TabDeco {
    pub badge: Option<Badge>,
    pub check: Option<bool>,
}

/// How many problems a tab (or row) has; `error` when any blocks
/// finishing creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Badge {
    pub count: usize,
    pub error: bool,
}

/// Colour of a warning mark: the warning or bad text colour.
fn mark_color(t: &Theme, error: bool) -> Color32 {
    if error { t.palette.bad } else { t.palette.warning }
}

/// Paint the warning mark (a dot) centred in `rect`.
pub fn paint_mark(painter: &egui::Painter, rect: egui::Rect, t: &Theme, error: bool) {
    painter.circle_filled(rect.center(), 3.5, mark_color(t, error));
}

/// A warning mark as a widget, for rows of tables and lists.
pub fn warning_mark(ui: &mut egui::Ui, error: bool) -> egui::Response {
    let t = current(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_mark(ui.painter(), rect, &t, error);
    }
    resp
}

/// [`tab`] with a badge or checklist mark.
pub fn tab_with(ui: &mut egui::Ui, selected: bool, label: &str, close: bool, deco: TabDeco) -> (egui::Response, bool) {
    let t = current(ui.ctx());
    let p = t.palette;
    let font = TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let pad = egui::vec2(9.0, 6.0);
    let close_w = if close { font.size + 4.0 } else { 0.0 };
    let badge_font = FontId::proportional((font.size - 2.0).max(9.0));
    let badge_galley = deco.badge.map(|b| ui.painter().layout_no_wrap(b.count.to_string(), badge_font.clone(), Color32::PLACEHOLDER));
    let badge_w = badge_galley.as_ref().map_or(0.0, |g| 14.0 + g.size().x + 3.0);
    let check = deco.check.filter(|_| deco.badge.is_none());
    let badge_w = if check.is_some() { 16.0 } else { badge_w };
    let size = egui::vec2(galley.size().x + 2.0 * pad.x + close_w + badge_w, galley.size().y + 2.0 * pad.y);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let close_rect = egui::Rect::from_min_max(egui::pos2(rect.max.x - close_w - pad.x * 0.5, rect.min.y), egui::pos2(rect.max.x - pad.x * 0.5, rect.max.y));
    let over_close = close && resp.hover_pos().is_some_and(|pos| close_rect.contains(pos));
    let closed = close && resp.clicked() && resp.interact_pointer_pos().is_some_and(|pos| close_rect.contains(pos));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let hovered = resp.hovered();
        if hovered && !selected {
            painter.rect_filled(rect, CornerRadius::same(t.widget_radius), p.surface);
        }
        if selected {
            let y = rect.bottom() - 1.0;
            painter.line_segment([egui::pos2(rect.left() + 4.0, y), egui::pos2(rect.right() - 4.0, y)], Stroke::new(2.0_f32, p.accent));
        }
        let text_color = if selected || hovered { p.text } else { p.weak };
        let label_w = galley.size().x;
        painter.galley(rect.min + pad, galley, text_color);
        if let (Some(b), Some(g)) = (deco.badge, badge_galley) {
            let x = rect.min.x + pad.x + label_w + 3.0;
            let mark = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 7.0), egui::vec2(14.0, 14.0));
            paint_mark(painter, mark, &t, b.error);
            let color = mark_color(&t, b.error);
            painter.galley(egui::pos2(mark.max.x + 1.0, rect.center().y - g.size().y / 2.0), g, color);
        }
        if let Some(done) = check {
            let mark = egui::Rect::from_min_size(egui::pos2(rect.min.x + pad.x + label_w + 3.0, rect.center().y - 6.0), egui::vec2(12.0, 12.0));
            crate::view::paint_step_mark(painter, mark, done);
        }
        if close {
            let c = if over_close { p.bad } else { p.weak };
            painter.text(close_rect.center(), egui::Align2::CENTER_CENTER, "×", font, c);
        }
    }
    (resp.on_hover_cursor(egui::CursorIcon::PointingHand), closed)
}

/// A row of tabs over a page. Returns true when the selection changed.
pub fn tab_strip<T: PartialEq + Copy>(ui: &mut egui::Ui, current: &mut T, tabs: &[(T, String)]) -> bool {
    let decorated: Vec<(T, String, TabDeco)> = tabs.iter().map(|(v, l)| (*v, l.clone(), TabDeco::default())).collect();
    tab_strip_with(ui, current, &decorated)
}

/// [`tab_strip`] with a badge or checklist mark per tab.
pub fn tab_strip_with<T: PartialEq + Copy>(ui: &mut egui::Ui, current: &mut T, tabs: &[(T, String, TabDeco)]) -> bool {
    let mut changed = false;
    strip_frame(ui, |ui| {
        for (v, label, deco) in tabs {
            if tab_with(ui, *current == *v, label, false, *deco).0.clicked() && *current != *v {
                *current = *v;
                changed = true;
            }
        }
    });
    changed
}

/// Lays out tabs edge to edge with the line under them that the page
/// hangs from.
pub fn strip_frame(ui: &mut egui::Ui, add_tabs: impl FnOnce(&mut egui::Ui)) {
    let t = current(ui.ctx());
    let r = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
            add_tabs(ui);
        })
        .response;
    let y = r.rect.bottom();
    ui.painter().line_segment([egui::pos2(ui.max_rect().left(), y), egui::pos2(ui.max_rect().right(), y)], Stroke::new(1.0_f32, t.palette.stroke));
    ui.add_space(4.0);
}

// ----- persistence -----

/// `gui.ini` in the config root ([`chummer_core::paths::config_root`]),
/// next to `sourcebooks.xml`.
pub fn config_path() -> Option<PathBuf> {
    chummer_core::paths::config_root().map(|p| p.join("gui.ini"))
}

/// The value of a `key=` line of a gui.ini.
pub fn config_get(text: &str, key: &str) -> Option<String> {
    text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_owned())
}

/// `text` with its `key=` line set to `value`; other lines are kept.
pub fn config_set(text: &str, key: &str, value: &str) -> String {
    let line = format!("{key}={value}");
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            if l.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
                found = true;
                line.clone()
            } else {
                l.to_owned()
            }
        })
        .collect();
    if !found {
        out.push(line);
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// A value saved in gui.ini.
pub fn load_value(key: &str) -> Option<String> {
    config_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| config_get(&t, key))
}

/// Save a gui.ini value, keeping the other lines.
pub fn save_value(key: &str, value: &str) -> std::io::Result<()> {
    let Some(path) = config_path() else { return Ok(()) };
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, config_set(&old, key, value))
}

/// The saved appearance; dark for new installs (no gui.ini).
pub fn load_appearance() -> Appearance {
    match config_path().and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(text) => Appearance::from_config(&text),
        None => Appearance::default(),
    }
}

pub fn save_appearance(a: &Appearance) -> std::io::Result<()> {
    let Some(path) = config_path() else { return Ok(()) };
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, a.to_config(&old))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_persists() {
        // New users (no gui.ini): dark.
        assert_eq!(Appearance::default().kind(), ThemeKind::Dark);
        assert_eq!(Appearance::from_config(""), Appearance::default());
        assert_eq!(Appearance::from_config("guided=true\n").kind(), ThemeKind::Dark);
        // Older gui.ini files: the Classic layout and its themes are gone;
        // the saved Workspace theme stays.
        assert_eq!(Appearance::from_config("layout=classic\ntheme=classic\n").kind(), ThemeKind::Dark);
        assert_eq!(Appearance::from_config("layout=classic\ntheme=graphite\nworkspace=light\n").kind(), ThemeKind::Light);
        assert_eq!(Appearance::from_config("workspace=graphite\n").kind(), ThemeKind::Dark);
        let a = Appearance::default().with_kind(ThemeKind::Light);
        let text = a.to_config("other=1\nworkspace=dark\n");
        assert_eq!(text, "other=1\nworkspace=light\n");
        assert_eq!(Appearance::from_config(&text), a);
        assert_eq!(ThemeKind::parse("workspace-light"), Some(ThemeKind::Light));
        for k in ThemeKind::ALL {
            assert_eq!(Theme::of(k).kind, k);
        }
        assert!(Theme::of(ThemeKind::Dark).dark() && !Theme::of(ThemeKind::Light).dark());
    }

    #[test]
    fn workspace_text_is_readable() {
        for w in [WsPalette::DARK, WsPalette::LIGHT] {
            for (name, fg) in [("text", w.text), ("muted", w.muted), ("accent", w.accent), ("physical", w.physical), ("stun", w.stun), ("warning", w.warning), ("error", w.error)] {
                for (bg_name, bg) in [("ground", w.ground), ("chrome", w.chrome), ("raised", w.raised), ("well", w.well)] {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "{name} on {bg_name} is {c:.2}:1");
                }
                // The current sidebar entry, selected and hovered rows.
                for (bg_name, bg) in [("selection", w.selection), ("hover", w.hover)] {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.0, "{name} on {bg_name} is {c:.2}:1");
                }
            }
            assert!(contrast(w.on_primary, w.primary) >= 4.5, "text on primary");
            // Badges and filled damage boxes.
            for (name, fill) in [("warning", w.warning), ("error", w.error), ("physical", w.physical), ("stun", w.stun)] {
                let c = contrast(w.on_badge, fill);
                assert!(c >= 4.5, "badge text on {name} is {c:.2}:1");
            }
            // Empty boxes and inputs must be visible against the cards.
            assert!(contrast(w.control, w.raised) >= 1.9, "control border on raised");
            // Empty boxes also have a `control` border.
            assert!(contrast(w.primary, w.well) >= 2.5, "filled Edge box against an empty one");
        }
    }

    #[test]
    fn glyphs_have_phosphor_icons() {
        for e in ["➕", "🗑", "📖", "🎲", "✖", "✨", "📂", "📝", "🔍", "💾", "⟲", "⟳", "✏", "🔗", "📎", "📁", "🔥", "🧪", "☰", "⚠", "✔", "🎭"] {
            let p = phosphor_for(e);
            assert_ne!(p, e, "{e} has no Phosphor icon");
            assert!(p.chars().all(|c| ('\u{E000}'..='\u{F8FF}').contains(&c)), "{e} maps outside the icon font");
        }
        assert_eq!(phosphor_for("x"), "x");
    }

    #[test]
    fn kind_round_trip() {
        for k in ThemeKind::ALL {
            assert_eq!(ThemeKind::parse(k.as_str()), Some(k));
        }
        assert_eq!(ThemeKind::parse(" Light "), Some(ThemeKind::Light));
        assert_eq!(ThemeKind::parse("workspace-dark"), Some(ThemeKind::Dark));
        for old in ["classic", "graphite", "neon"] {
            assert_eq!(ThemeKind::parse(old), None);
        }
        assert_eq!(ThemeKind::default(), ThemeKind::Dark);
    }

    #[test]
    fn config_file() {
        assert_eq!(config_get("", "workspace"), None);
        assert_eq!(config_get("workspace = light\n", "workspace").as_deref(), Some("light"));
        assert_eq!(config_set("", "workspace", "light"), "workspace=light\n");
        let s = config_set("other=1\nworkspace=light\n", "workspace", "dark");
        assert_eq!(s, "other=1\nworkspace=dark\n");
    }

    fn luminance(c: Color32) -> f64 {
        let ch = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn text_is_readable() {
        for k in ThemeKind::ALL {
            let p = Theme::of(k).palette;
            for (name, fg) in [("text", p.text), ("weak", p.weak), ("accent", p.accent), ("warning", p.warning), ("physical", p.physical), ("stun", p.stun), ("good", p.good), ("bad", p.bad)] {
                for (bg_name, bg) in [("panel", p.panel), ("window", p.window), ("field", p.field)] {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "{k:?}: {name} on {bg_name} is {c:.2}:1");
                }
            }
            assert!(contrast(p.selection_text, p.selection) >= 4.5, "{k:?}: selected text");
            assert!(contrast(p.on_accent, p.accent) >= 4.5, "{k:?}: text on accent");
            assert!(contrast(p.text, p.surface) >= 4.5, "{k:?}: button text");
        }
    }

    #[test]
    fn workspace_states_are_readable() {
        for k in ThemeKind::ALL {
            let w = Theme::of(k).ws;
            for (name, fg) in [("text", w.text), ("muted", w.muted), ("success", w.success), ("warning", w.warning), ("error", w.error), ("accent", w.accent)] {
                for (bg_name, bg) in [("raised", w.raised), ("ground", w.ground)] {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "{k:?}: {name} on {bg_name} is {c:.2}:1");
                }
            }
        }
    }

    #[test]
    fn fonts_keep_default_fallbacks() {
        for k in ThemeKind::ALL {
            let f = Theme::of(k).fonts();
            let prop = &f.families[&FontFamily::Proportional];
            assert!(prop.len() > 1, "{k:?} dropped egui's fallback fonts");
            assert!(f.families.contains_key(&FontFamily::Name(BOLD.into())));
            for name in prop {
                assert!(f.font_data.contains_key(name), "{name} has no data");
            }
        }
    }
}
