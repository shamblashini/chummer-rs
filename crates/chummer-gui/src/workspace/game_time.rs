//! In-game time: how days are named, the month to pick one from, and the
//! campaign's clock in the top bar (kept on its server, set by the GM:
//! `chummer_sync::commlink::Clock`).

use std::collections::BTreeSet;

use chummer_core::calendar::{day_number, day_of_week, day_parts, read_day, week_of, write_day, DayStyle, MONTHS, WEEKDAYS};
use chummer_core::lang::Language;
use chummer_sync::commlink::{Clock, ClockChange, CommChange, CommCopies};
use chummer_sync::PlayerSession;
use eframe::egui::{self, Align2, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use super::widgets::{self, Look};
use super::icons;
use crate::theme;

const DAY: i64 = 86_400;

/// What dates are told against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Now {
    /// Today in the game (none: the campaign has no clock).
    pub day: Option<i64>,
    /// The year of dates that do not say theirs.
    pub year: i32,
}

impl Now {
    pub fn of(c: &CommCopies) -> Now {
        let day = c.game_now().map(|s| s.div_euclid(DAY));
        Now { day, year: day.map_or(2080, |d| day_parts(d).0) }
    }
}

/// "18 March 2080".
pub(super) fn long(lang: &Language, day: i64) -> String {
    let (y, m, d) = day_parts(day);
    format!("{d} {} {y}", lang.tr(MONTHS[m as usize - 1]))
}

/// "Monday, 18 March 2080"; "Today, …" and "Yesterday, …" from `today`.
pub(super) fn named(lang: &Language, day: i64, today: Option<i64>) -> String {
    let first = match today.map(|t| t - day) {
        Some(0) => lang.tr("Today"),
        Some(1) => lang.tr("Yesterday"),
        _ => lang.tr(WEEKDAYS[day_of_week(day)]),
    };
    format!("{first}, {}", long(lang, day))
}

/// The day a date's words name, when they name one (not a week alone).
pub(super) fn day_in(words: &str, year: i32) -> Option<i64> {
    read_day(words, year).filter(|(_, s)| *s != DayStyle::Week || words.contains('(')).map(|d| d.0)
}

/// A day's words as they are shown (`day_in`), or as they are.
pub(super) fn shown(lang: &Language, words: &str, now: Now) -> String {
    day_in(words, now.year).map_or_else(|| words.to_owned(), |d| named(lang, d, now.day))
}

/// The first of the month `by` months from the one `day` is in.
fn month_at(day: i64, by: i32) -> i64 {
    let (y, m, _) = day_parts(day);
    let n = y * 12 + m as i32 - 1 + by;
    day_number(n.div_euclid(12), n.rem_euclid(12) as u32 + 1, 1).unwrap_or(day)
}

/// The height [`month`] takes.
const CELL: f32 = 26.0;

/// A month to pick a day from: the one of `on`, or else of `home`; `now`
/// is ringed, `marks` have a dot. Returns the day clicked.
pub(super) fn month(ui: &mut Ui, lang: &Language, on: Option<i64>, now: Option<i64>, marks: &BTreeSet<i64>, home: i64, width: f32) -> Option<i64> {
    let ws = theme::ws(ui);
    let id = ui.id().with("game_month");
    let at = on.unwrap_or(home);
    // (What was turned to stays until another day is picked.)
    let mut first = ui.data(|d| d.get_temp::<(i64, i64)>(id)).filter(|x| x.0 == at).map_or_else(|| month_at(at, 0), |x| x.1);
    let mut picked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 2.0);
        ui.horizontal(|ui| {
            let (y, m, _) = day_parts(first);
            for (glyph, tip, by) in [(icons::CARET_DOUBLE_LEFT, "A year back", -12), (icons::CARET_LEFT, "A month back", -1)] {
                if widgets::icon_button(ui, glyph, 24.0).on_hover_text(lang.tr(tip)).clicked() {
                    first = month_at(first, by);
                }
            }
            let (r, _) = ui.allocate_exact_size(egui::vec2(width - 96.0, 24.0), Sense::hover());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{} {y}", lang.tr(MONTHS[m as usize - 1])), widgets::bold(12.5), ws.text);
            for (glyph, tip, by) in [(icons::CARET_RIGHT, "A month on", 1), (icons::CARET_DOUBLE_RIGHT, "A year on", 12)] {
                if widgets::icon_button(ui, glyph, 24.0).on_hover_text(lang.tr(tip)).clicked() {
                    first = month_at(first, by);
                }
            }
        });
        let w = (width / 7.0).floor();
        let (head, _) = ui.allocate_exact_size(egui::vec2(width, 16.0), Sense::hover());
        for (k, d) in WEEKDAYS.iter().enumerate() {
            let short: String = lang.tr(d).chars().take(2).collect();
            ui.painter().text(egui::pos2(head.left() + w * (k as f32 + 0.5), head.center().y), Align2::CENTER_CENTER, short, FontId::proportional(10.5), ws.muted);
        }
        // (Always six weeks: the arrows stay where they are.)
        let (grid, _) = ui.allocate_exact_size(egui::vec2(width, CELL * 6.0), Sense::hover());
        let (start, m) = (first - day_of_week(first) as i64, day_parts(first).1);
        for k in 0..42 {
            let day = start + k;
            let cell = Rect::from_min_size(egui::pos2(grid.left() + w * (k % 7) as f32, grid.top() + CELL * (k / 7) as f32), egui::vec2(w, CELL));
            let r = ui.interact(cell, id.with(k), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let box_ = Rect::from_center_size(cell.center(), egui::vec2(w - 4.0, CELL - 2.0));
            let (_, month, d) = day_parts(day);
            let is = on == Some(day);
            if is || r.hovered() {
                ui.painter().rect_filled(box_, CornerRadius::same(5), if is { ws.primary } else { ws.hover });
            }
            if now == Some(day) && !is {
                ui.painter().rect_stroke(box_, CornerRadius::same(5), Stroke::new(1.0_f32, ws.primary), StrokeKind::Inside);
            }
            let ink = if is { ws.on_primary } else if month == m { ws.text } else { ws.muted.gamma_multiply(0.6) };
            ui.painter().text(box_.center(), Align2::CENTER_CENTER, d.to_string(), FontId::proportional(12.0), ink);
            if marks.contains(&day) {
                ui.painter().circle_filled(egui::pos2(box_.center().x, box_.bottom() - 3.5), 1.5, if is { ws.on_primary } else { ws.accent });
            }
            if r.on_hover_text(named(lang, day, now)).clicked() {
                picked = Some(day);
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, (picked.unwrap_or(at), if picked.is_some_and(|p| month_at(p, 0) != first) { month_at(picked.unwrap_or(at), 0) } else { first })));
    picked
}

/// The campaign's clock in the top bar.
#[derive(Default)]
pub(crate) struct ClockChip {
    /// The campaign it was read of, and what it was.
    of: String,
    clock: Option<Clock>,
    now: Option<i64>,
    /// The day picked for a clock not set yet.
    first: Option<i64>,
    time: String,
    editing: bool,
}

/// How much of the clock there is room for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Room {
    /// "Mon, 18 Mar 2080, 19:04"
    Full,
    /// "18 Mar, 19:04"
    Short,
    Icon,
}

const FONT: f32 = 12.0;

impl ClockChip {
    /// Reads the clock (it keeps what it had while the session is busy).
    pub fn read(&mut self, session: &PlayerSession) {
        let of = session.link().campaign.to_string();
        if self.of != of {
            *self = ClockChip { of, ..Default::default() };
        }
        if let Some(r) = session.try_replica() {
            (self.clock, self.now) = (r.commlink().clock(), r.commlink().game_now());
        }
    }

    fn text(&self, lang: &Language, room: Room) -> String {
        let Some(now) = self.now else {
            return if room == Room::Full { lang.tr("In-game time") } else { String::new() };
        };
        let (_, m, d) = day_parts(now.div_euclid(DAY));
        let short = |s: &str| lang.tr(s).chars().take(3).collect::<String>();
        let time = clock(now);
        match room {
            Room::Full => format!("{}, {d} {} {}, {time}", short(WEEKDAYS[day_of_week(now.div_euclid(DAY))]), short(MONTHS[m as usize - 1]), day_parts(now.div_euclid(DAY)).0),
            Room::Short => format!("{d} {}, {time}", short(MONTHS[m as usize - 1])),
            Room::Icon => String::new(),
        }
    }

    /// Its width; none: not shown (a player of a campaign without one).
    pub fn width(&self, ui: &Ui, lang: &Language, gm: bool, room: Room) -> Option<f32> {
        (gm || self.now.is_some()).then(|| {
            let t = self.text(lang, room);
            if t.is_empty() { 26.0 } else { widgets::text_width(ui, &t, &FontId::proportional(FONT)) + 38.0 }
        })
    }

    pub fn ui(&mut self, ui: &mut Ui, lang: &Language, session: &PlayerSession, gm: bool, room: Room) {
        let Some(width) = self.width(ui, lang, gm, room) else { return };
        let ws = theme::ws(ui);
        let text = self.text(lang, room);
        let (rect, r) = ui.allocate_exact_size(egui::vec2(width, 26.0), if gm { Sense::click() } else { Sense::hover() });
        let flows = self.clock.is_some_and(|c| c.flows);
        if flows {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(5));
        }
        let id = egui::Id::new("game_clock_popup");
        let open = egui::Popup::is_id_open(ui.ctx(), id);
        if gm && (r.hovered() || open) {
            ui.painter().rect_filled(rect, CornerRadius::same(6), ws.hover);
        }
        let ink = if self.now.is_some() { ws.text } else { ws.muted };
        let glyph = if self.now.is_none() || flows { icons::CLOCK } else { icons::PAUSE_CIRCLE };
        icons::paint(ui.painter(), Rect::from_min_size(egui::pos2(rect.left() + 5.0, rect.center().y - 8.0), Vec2::splat(16.0)), glyph, 14.0, if flows { ws.accent } else { ws.muted });
        ui.painter().text(egui::pos2(rect.left() + 27.0, rect.center().y), Align2::LEFT_CENTER, text, FontId::proportional(FONT), ink);
        let r = if open { r } else { r.on_hover_text(self.tip(lang, gm)) };
        if !gm {
            return;
        }
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut todo = Vec::new();
        egui::Popup::menu(&r).id(id).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| self.form(ui, lang, session, &mut todo));
        if !egui::Popup::is_id_open(ui.ctx(), id) {
            (self.first, self.editing) = (None, false);
        }
        if !todo.is_empty() {
            session.edit_commlink(|c| {
                for x in todo {
                    c.queue(CommChange::Clock(x));
                }
            });
            ui.ctx().request_repaint();
        }
    }

    fn tip(&self, lang: &Language, gm: bool) -> String {
        let Some((now, c)) = self.now.zip(self.clock) else {
            return lang.tr("Set what day and time it is in the game. New commlink messages get it.");
        };
        let day = now.div_euclid(DAY);
        let state = match (c.flows, c.running) {
            (true, _) => lang.tr("The in-game time runs while the GM is here."),
            (false, true) => lang.tr("The in-game time stands still until the GM is here."),
            _ => lang.tr("The in-game time stands still."),
        };
        let mut t = format!("{}, {}\n{}\n{state}", named(lang, day, None), clock(now), lang.tr_fmt("Week {0}", &[&week_of(day).1]));
        if gm {
            t = format!("{t}\n{}", lang.tr("Click to change it."));
        }
        t
    }

    /// The GM's: the day, the time, time going by, whether it runs.
    fn form(&mut self, ui: &mut Ui, lang: &Language, session: &PlayerSession, todo: &mut Vec<ClockChange>) {
        const W: f32 = 280.0;
        let ws = theme::ws(ui);
        ui.set_width(W);
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        let set = self.now;
        let day = match (set, self.first) {
            (Some(n), _) => n.div_euclid(DAY),
            (None, Some(d)) => d,
            (None, None) => {
                let d = guess(session);
                (self.first, self.time) = (Some(d), "19:00".to_owned());
                d
            }
        };
        if let Some(n) = set.filter(|_| !self.editing) {
            self.time = clock(n);
        }
        ui.horizontal(|ui| {
            let r = widgets::text_field(ui, &mut self.time, &lang.tr("22:10"), 62.0);
            self.editing = r.has_focus();
            if let (true, Some(n), Some(t)) = (r.lost_focus(), set, minutes(&self.time)) {
                if clock(n) != clock(t * 60) {
                    todo.push(ClockChange::Set(day * DAY + t * 60));
                }
            }
            let room = ui.available_width();
            ui.label(widgets::text(widgets::fit_text(ui, &named(lang, day, None), &FontId::proportional(12.0), room), widgets::Role::Body, ws.text));
        });
        if let Some(d) = month(ui, lang, Some(day), set.map(|n| n.div_euclid(DAY)), &BTreeSet::new(), day, W) {
            match set {
                Some(n) => todo.push(ClockChange::Set(d * DAY + n.rem_euclid(DAY))),
                None => self.first = Some(d),
            }
        }
        let Some(c) = self.clock else {
            let t = minutes(&self.time);
            if ui.add_enabled_ui(t.is_some(), |ui| widgets::button(ui, Some(icons::CHECK), &lang.tr("Start the clock here"), Look::Primary, widgets::CONTROL_H)).inner.on_disabled_hover_text(lang.tr("Write the time as 22:10")).clicked() {
                todo.extend(t.map(|t| ClockChange::Set(day * DAY + t * 60)));
            }
            return;
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            widgets::cell(ui, 34.0, 24.0, |ui| ui.label(widgets::text(lang.tr("Later"), widgets::Role::Caption, ws.muted)));
            for (text, by) in [("10 min", 600), ("1 hour", 3600), ("8 hours", 8 * 3600), ("1 day", DAY)] {
                if widgets::button(ui, None, &lang.tr(text), Look::Secondary, 24.0).clicked() {
                    todo.push(ClockChange::Pass(by));
                }
            }
        });
        if widgets::check_box(ui, c.running, &lang.tr("Runs while you are here")).on_hover_text(lang.tr("As fast as real time. It stands still when your app is closed.")).clicked() {
            todo.push(ClockChange::Run(!c.running));
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        if widgets::menu_entry(ui, false, Some(icons::X), &lang.tr("No in-game time"), "", true) {
            todo.push(ClockChange::Off);
            ui.close();
        }
    }
}

fn clock(secs: i64) -> String {
    let m = secs.rem_euclid(DAY) / 60;
    format!("{:02}:{:02}", m / 60, m % 60)
}

fn minutes(t: &str) -> Option<i64> {
    super::commlink_when::minutes(t.trim())
}

/// Where a new clock may begin: the last day the characters' calendars or
/// the commlinks know, else today in 2080.
fn guess(session: &PlayerSession) -> i64 {
    let known = session.try_replica().and_then(|r| {
        let sheets = r.characters().filter_map(|c| r.character(c)).filter_map(|ch| chummer_core::calendar::weeks(ch).last().map(|w| w.monday())).filter_map(|(y, m, d)| day_number(y, m, d));
        let c = r.commlink();
        let said = c.messages.values().filter_map(|m| day_in(chummer_sync::commlink::split_date(m.game_date.as_deref()?).0, 0)).filter(|d| day_parts(*d).0 > 0);
        sheets.chain(said).max()
    });
    known.unwrap_or_else(|| {
        let (_, m, d) = day_parts(chummer_core::campaign::now_ms().div_euclid(DAY * 1000));
        day_number(2080, m, d).unwrap_or_default()
    })
}

/// A picked day as it is written.
pub(super) fn written(day: i64) -> String {
    write_day(day, DayStyle::DayMonth { year: true })
}
