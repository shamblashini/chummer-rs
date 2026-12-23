//! Moving messages in time (the GM's, `commlink_gm`): what a group's new
//! dates and places are. A group keeps its order and the time between its
//! messages; it goes where its dates belong, or, put at a place, takes
//! dates that belong there.

use std::collections::BTreeSet;

use chummer_core::calendar::{read_day, write_day, DayStyle};
use chummer_core::lang::Language;
use chummer_sync::commlink::{split_date, Message, Moved, Place};
use eframe::egui::{self, Ui};

use super::widgets::{self, Look};
use super::{dialog, icons};
use crate::theme;

const DAY: i64 = 24 * 60;
const NOON: i64 = 12 * 60;

/// When a message was, as a day and minutes into it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stamp {
    day: i64,
    min: Option<i64>,
    /// By the real clock: it has no in-game date.
    real: bool,
}

impl Stamp {
    /// (None: its date is words.)
    fn of(m: &Message, year: i32) -> Option<Stamp> {
        match m.game_date.as_deref().map(split_date).filter(|d| !d.0.is_empty()) {
            Some((d, t)) => Some(Stamp { day: read_day(d, year)?.0, min: t.and_then(minutes), real: false }),
            None => {
                let local = local_minutes(m.at);
                Some(Stamp { day: local.div_euclid(DAY), min: Some(local.rem_euclid(DAY)), real: true })
            }
        }
    }

    /// Whether the two are of one clock (a real date says nothing about
    /// one in 2080).
    fn near(self, o: Stamp) -> bool {
        self.real == o.real || (self.day - o.day).abs() <= 400
    }

    fn after(self, o: Stamp) -> bool {
        self.near(o) && (self.day > o.day || self.day == o.day && matches!((self.min, o.min), (Some(a), Some(b)) if a > b))
    }
}

/// Minutes since 1970 on this computer's clock.
fn local_minutes(at: i64) -> i64 {
    use chrono::{Local, Offset, TimeZone};
    let secs = at.div_euclid(1000);
    let offset = Local.timestamp_opt(secs, 0).single().map_or(0, |t| i64::from(t.offset().fix().local_minus_utc()));
    (secs + offset).div_euclid(60)
}

/// "22:10" in minutes.
fn minutes(t: &str) -> Option<i64> {
    split_date(&format!("x, {t}")).1?;
    let (h, m) = t.split_once(':')?;
    Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
}

fn clock(min: i64) -> String {
    format!("{:02}:{:02}", min / 60, min % 60)
}

fn joined(day: &str, min: Option<i64>) -> String {
    min.map_or_else(|| day.to_owned(), |m| format!("{day}, {}", clock(m)))
}

/// The year of days written without one: that of `days`, or the
/// conversation's.
pub(super) fn year(days: &[String], list: &[&Message]) -> i32 {
    let of = |d: &str| read_day(d, 0).filter(|d| d.0 > 0).and_then(|d| write_day(d.0, DayStyle::Iso).get(..4)?.parse().ok());
    days.iter().find_map(|d| of(d)).or_else(|| list.iter().find_map(|m| of(split_date(m.game_date.as_deref()?).0))).unwrap_or(2080)
}

/// A date as it is typed: the day, the time, and the minutes between
/// messages.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct When {
    pub day: String,
    pub time: String,
    pub apart: String,
}

impl When {
    /// A message's own.
    pub fn of(m: &Message) -> When {
        match m.game_date.as_deref().map(split_date) {
            Some((d, t)) => When { day: d.to_owned(), time: t.unwrap_or_default().to_owned(), apart: String::new() },
            None => {
                let l = local_minutes(m.at);
                When { day: write_day(l.div_euclid(DAY), DayStyle::Iso), time: clock(l.rem_euclid(DAY)), apart: String::new() }
            }
        }
    }

    pub fn apart(&self) -> Option<i64> {
        self.apart.trim().parse().ok().filter(|n| (0..=DAY).contains(n))
    }

    /// Something typed that cannot be used, in words.
    fn wrong(&self) -> Option<&'static str> {
        let time = self.time.trim();
        if !time.is_empty() && minutes(time).is_none() {
            Some("Write the time as 22:10")
        } else if !time.is_empty() && self.day.trim().is_empty() {
            Some("A time needs its day")
        } else if !self.apart.trim().is_empty() && self.apart().is_none() {
            Some("Write the minutes as a number")
        } else {
            None
        }
    }

    /// Later (or earlier) by `by` minutes; an empty day is `else_day`.
    pub fn step(&mut self, by: i64, else_day: &str, year: i32) {
        let text = if self.day.trim().is_empty() { else_day } else { self.day.trim() };
        let Some((day, style)) = read_day(text, year) else { return };
        let own = minutes(self.time.trim());
        let at = day * DAY + own.unwrap_or(NOON) + by;
        // (Back on the day it says: in its own words.)
        self.day = if at.div_euclid(DAY) == day { text.to_owned() } else { write_day(at.div_euclid(DAY), style) };
        if own.is_some() || by % DAY != 0 {
            self.time = clock(at.rem_euclid(DAY));
        }
    }
}

/// The messages' days, worded as they are already (one day has one line).
fn day_text(day: i64, style: DayStyle, typed: &str, list: &[&Message], year: i32) -> String {
    let same = |d: &str| read_day(d, year).is_some_and(|x| x.0 == day);
    if same(typed) {
        return typed.to_owned();
    }
    list.iter().filter_map(|m| m.game_date.as_deref()).map(|d| split_date(d).0).find(|d| same(d)).map_or_else(|| write_day(day, style), str::to_owned)
}

/// The group's times when its first message is at `start`: the same time
/// between them. What has no date it can be told from follows the one
/// before it.
fn chain(own: &[Option<Stamp>], start: (i64, Option<i64>)) -> Vec<(i64, Option<i64>)> {
    let first = own.first().copied().flatten();
    let shift = |to: (i64, Option<i64>), from: Stamp| (from, to.0 - from.day, to.1.zip(from.min).map_or(0, |(a, b)| a - b));
    let mut from = first.map(|s| shift(start, s));
    let mut out = vec![start];
    for s in own.iter().skip(1) {
        let last = *out.last().expect("the first");
        let next = match (s, from) {
            (Some(s), Some((a, days, mins))) if s.near(a) => match s.min {
                Some(m) => {
                    let at = (s.day + days) * DAY + m + mins;
                    (at.div_euclid(DAY), Some(at.rem_euclid(DAY)))
                }
                None => (s.day + days, last.1.filter(|_| s.day + days == last.0)),
            },
            (Some(s), _) => {
                from = Some(shift(last, *s));
                last
            }
            (None, _) => last,
        };
        out.push(next);
    }
    out
}

/// The picked messages of `list` (in order) with the first at `w`: their
/// new dates, and the places those belong at.
pub(super) fn redate(list: &[&Message], picked: &BTreeSet<u64>, w: &When, year: i32) -> Vec<Moved> {
    let group: Vec<&&Message> = list.iter().filter(|m| picked.contains(&m.id)).collect();
    let own: Vec<Option<Stamp>> = group.iter().map(|m| Stamp::of(m, year)).collect();
    let Some(first) = own.first().copied() else { return Vec::new() };
    let (day, time) = (w.day.trim(), minutes(w.time.trim()));
    let stay = |m: &Message, game_date| Moved { id: m.id, place: Place::Same, game_date, at: None };
    if day.is_empty() {
        return group.iter().map(|m| stay(m, None)).collect();
    }
    let Some((start, style)) = read_day(day, year) else {
        // Words: the same for all.
        let at = |k: usize| time.map(|t| (t + w.apart().unwrap_or(0) * k as i64).min(DAY - 1));
        return group.iter().enumerate().map(|(k, m)| stay(m, Some(joined(day, at(k))))).collect();
    };
    let own_time = first.and_then(|s| s.min);
    let mut new = match w.apart() {
        Some(n) => {
            let from = start * DAY + time.or(own_time).unwrap_or(NOON);
            (0..group.len() as i64).map(|k| from + k * n).map(|t| (t.div_euclid(DAY), Some(t.rem_euclid(DAY)))).collect()
        }
        None => chain(&own, (start, time)),
    };
    // The time was taken out: only days are left.
    if time.is_none() && own_time.is_some() && w.apart().is_none() {
        new = chain(&own, (start, own_time)).into_iter().map(|(d, _)| (d, None)).collect();
    }
    let others: Vec<(usize, u64, Option<Stamp>)> = list.iter().enumerate().filter(|(_, m)| !picked.contains(&m.id)).map(|(k, m)| (k, m.id, Stamp::of(m, year))).collect();
    group
        .iter()
        .zip(new)
        .map(|(m, (day_n, min))| {
            let s = Stamp { day: day_n, min, real: false };
            let k = list.iter().position(|x| x.id == m.id).unwrap_or(0);
            let before = others.iter().rev().find(|o| o.0 < k).and_then(|o| o.2);
            let after = others.iter().find(|o| o.0 > k).and_then(|o| o.2);
            let fits = !before.is_some_and(|b| b.after(s)) && !after.is_some_and(|a| s.after(a));
            let place = match others.iter().find(|o| o.2.is_some_and(|x| x.after(s))) {
                _ if fits => Place::Same,
                Some(o) => Place::Before(o.1),
                None => Place::End,
            };
            Moved { id: m.id, place, game_date: Some(joined(&day_text(day_n, style, day, list, year), min)), at: None }
        })
        .collect()
}

/// The picked messages of `list` put before message `before` (none: at
/// the end). Dates that do not belong there become those of the place.
pub(super) fn put(list: &[&Message], picked: &BTreeSet<u64>, before: Option<u64>, year: i32) -> Vec<Moved> {
    let group: Vec<&&Message> = list.iter().filter(|m| picked.contains(&m.id)).collect();
    if group.is_empty() {
        return Vec::new();
    }
    let place = before.map_or(Place::End, Place::Before);
    let at = before.and_then(|b| list.iter().position(|m| m.id == b)).unwrap_or(list.len());
    let front = list[..at].iter().rev().find(|m| !picked.contains(&m.id));
    let next = list[at..].iter().find(|m| !picked.contains(&m.id));
    let own: Vec<Option<Stamp>> = group.iter().map(|m| Stamp::of(m, year)).collect();
    let (f, n) = (front.and_then(|m| Stamp::of(m, year)), next.and_then(|m| Stamp::of(m, year)));
    let fits = own.iter().flatten().all(|s| f.is_none_or(|f| s.near(f) && !f.after(*s)) && n.is_none_or(|n| s.near(n) && !s.after(n)));
    let Some(by) = front.or(next).filter(|_| !fits) else {
        return group.iter().map(|m| Moved { id: m.id, place, game_date: m.game_date.clone(), at: None }).collect();
    };
    let r = Stamp::of(by, year);
    if by.game_date.is_none() {
        // Among undated ones: undated, by the real clock.
        let last = next.filter(|m| m.game_date.is_none()).map_or_else(chummer_core::campaign::now_ms, |m| m.at);
        let real = group.iter().all(|m| m.game_date.is_none());
        let when = |m: &Message| if real { (by.at + (m.at - group[0].at).max(0)).min(last) } else { by.at };
        return group.iter().map(|m| Moved { id: m.id, place, game_date: None, at: Some(when(m)) }).collect();
    }
    let Some(r) = r else {
        return group.iter().map(|m| Moved { id: m.id, place, game_date: by.game_date.clone(), at: None }).collect();
    };
    let text = split_date(by.game_date.as_deref().unwrap_or_default()).0;
    let style = read_day(text, year).map_or(DayStyle::Iso, |d| d.1);
    // An undated one has no time in the game.
    let mine = own[0].filter(|s| !s.real).and_then(|s| s.min);
    let mut new = chain(&own, (r.day, mine.map(|m| r.min.unwrap_or(m))));
    // Before everything: the last of them is when the next was.
    if let (None, Some(&(d, Some(m))), Some(Stamp { min: Some(at), .. })) = (front, new.last(), n) {
        let over = d * DAY + m - (r.day * DAY + at);
        for (d, m) in &mut new {
            if let Some(min) = *m {
                let t = *d * DAY + min - over;
                (*d, *m) = (t.div_euclid(DAY), Some(t.rem_euclid(DAY)));
            }
        }
    }
    group
        .iter()
        .zip(new)
        .map(|(m, (day, min))| {
            let s = Stamp { day, min, real: false };
            let (day, min) = match n.filter(|n| s.after(*n)) {
                Some(n) => (n.day, n.min.or(min)),
                None => (day, min),
            };
            Moved { id: m.id, place, game_date: Some(joined(&day_text(day, style, text, list, year), min)), at: None }
        })
        .collect()
}

/// What puts the messages of `moves` back as they are in `list`.
pub(super) fn back(list: &[&Message], moves: &[Moved]) -> Vec<Moved> {
    let gone: BTreeSet<u64> = moves.iter().map(|m| m.id).collect();
    list.iter()
        .enumerate()
        .filter(|(_, m)| gone.contains(&m.id))
        .map(|(k, m)| {
            let next = list[k..].iter().find(|x| !gone.contains(&x.id));
            Moved { id: m.id, place: next.map_or(Place::End, |x| Place::Before(x.id)), game_date: m.game_date.clone(), at: Some(m.at) }
        })
        .collect()
}

/// The day and time to type, with steps earlier and later, the minutes
/// between messages, and the days on offer.
pub(super) fn fields(ui: &mut Ui, lang: &Language, w: &mut When, days: &[String], else_day: &str, year: i32, many: bool) {
    const W: f32 = 300.0;
    let ws = theme::ws(ui);
    ui.set_width(W);
    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
    ui.horizontal(|ui| {
        widgets::text_field(ui, &mut w.day, &lang.tr("Day"), W - 76.0);
        widgets::text_field(ui, &mut w.time, &lang.tr("22:10"), 70.0);
    });
    if let Some(t) = w.wrong() {
        dialog::warning(ui, lang.tr(t));
    }
    let steps = [("1 week", 7 * DAY), ("1 day", DAY), ("1 hour", 60), ("10 min", 10)];
    let known = read_day(if w.day.trim().is_empty() { else_day } else { w.day.trim() }, year).is_some();
    for (label, sign) in [("Earlier", -1), ("Later", 1)] {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            widgets::cell(ui, 46.0, 24.0, |ui| ui.label(widgets::text(lang.tr(label), widgets::Role::Caption, ws.muted)));
            for (text, by) in steps {
                let r = ui.add_enabled_ui(known, |ui| widgets::button(ui, None, &lang.tr(text), Look::Secondary, 24.0)).inner;
                if r.on_disabled_hover_text(lang.tr("Only from a day such as “Week 12, 2072” or “24 Mar 2072”")).clicked() {
                    w.step(sign * by, else_day, year);
                }
            }
        });
    }
    ui.horizontal(|ui| {
        widgets::text_field(ui, &mut w.apart, &lang.tr("Min"), 46.0);
        let text = if many { lang.tr("minutes between them (empty: as it is)") } else { lang.tr("minutes later after each message sent") };
        ui.label(widgets::text(text, widgets::Role::Caption, ws.muted));
    });
    if !days.is_empty() {
        ui.spacing_mut().item_spacing.y = 0.0;
        for d in days {
            if widgets::menu_entry(ui, w.day.trim() == d, Some(icons::CALENDAR_BLANK), d, "", true) {
                w.day.clone_from(d);
            }
        }
    }
}

/// Whether what is typed can be used.
pub(super) fn usable(w: &When) -> bool {
    w.wrong().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chummer_sync::commlink::{Body, Ident};

    /// Messages 1, 2, 3…, each a minute of the real clock after the other.
    fn thread(dates: &[Option<&str>]) -> Vec<Message> {
        dates.iter().enumerate().map(|(k, d)| Message { id: k as u64 + 1, seq: 1, pos: k as u64, thread: 1, from: Ident::Npc(chummer_sync::commlink::NpcId(1)), author: None, written_by_gm: false, at: 1_790_000_000_000 + k as i64 * 60_000, game_date: d.map(str::to_owned), body: Body::Text("x".into()) }).collect()
    }

    /// The thread after `moves`, as the server does them.
    fn after(list: &[Message], moves: &[Moved]) -> Vec<(u64, String)> {
        let mut out = list.to_vec();
        for x in moves {
            let k = out.iter().position(|m| m.id == x.id).unwrap();
            let mut m = out.remove(k);
            m.game_date.clone_from(&x.game_date);
            m.at = x.at.unwrap_or(m.at);
            let to = match x.place {
                Place::Same => k,
                Place::End => out.len(),
                Place::Before(b) => out.iter().position(|o| o.id == b).unwrap(),
            };
            out.insert(to, m);
        }
        out.into_iter().map(|m| (m.id, m.game_date.unwrap_or_default())).collect()
    }

    fn when(day: &str, time: &str, apart: &str) -> When {
        When { day: day.into(), time: time.into(), apart: apart.into() }
    }

    fn ids(v: &[(u64, String)]) -> Vec<u64> {
        v.iter().map(|x| x.0).collect()
    }

    #[test]
    fn a_group_goes_back_in_time_and_to_its_place() {
        let t = thread(&[Some("Week 11, 2072 (14 Mar), 10:00"), Some("Week 12, 2072 (21 Mar), 9:00"), Some("Week 12, 2072 (21 Mar), 22:10"), Some("Week 12, 2072 (21 Mar), 22:25"), Some("Week 12, 2072 (22 Mar), 0:05")]);
        let list: Vec<&Message> = t.iter().collect();
        let picked = BTreeSet::from([3, 4, 5]);
        let mut w = When::of(list[2]);
        w.step(-3 * DAY, "", 2072);
        w.step(-60, "", 2072);
        assert_eq!((w.day.as_str(), w.time.as_str()), ("Week 11, 2072 (18 Mar)", "21:10"));
        let moves = redate(&list, &picked, &w, 2072);
        let got = after(&t, &moves);
        assert_eq!(ids(&got), [1, 3, 4, 5, 2]);
        assert_eq!([&got[1].1, &got[2].1, &got[3].1], ["Week 11, 2072 (18 Mar), 21:10", "Week 11, 2072 (18 Mar), 21:25", "Week 11, 2072 (18 Mar), 23:05"]);
        // Undone: all as it was.
        let undo = back(&list, &moves);
        let now: Vec<Message> = got.iter().map(|(id, d)| Message { game_date: Some(d.clone()), ..t[*id as usize - 1].clone() }).collect();
        assert_eq!(after(&now, &undo), t.iter().map(|m| (m.id, m.game_date.clone().unwrap())).collect::<Vec<_>>());
        // A little earlier: it stays where it is.
        assert!(redate(&list, &picked, &when("Week 12, 2072 (21 Mar)", "22:00", ""), 2072).iter().all(|m| m.place == Place::Same));
    }

    #[test]
    fn dates_without_times_and_chats_without_dates() {
        // A live chat becomes one of the past, minutes and all.
        let t = thread(&[None, None, None]);
        let list: Vec<&Message> = t.iter().collect();
        let all = BTreeSet::from([1, 2, 3]);
        let got = after(&t, &redate(&list, &all, &when("3 May 2079", "23:59", ""), 2080));
        assert_eq!(got.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["3 May 2079, 23:59", "4 May 2079, 00:00", "4 May 2079, 00:01"]);
        // Days only: times dealt out, or left out.
        let t = thread(&[Some("Week 12, 2072"), Some("Week 12, 2072"), Some("Week 13, 2072")]);
        let list: Vec<&Message> = t.iter().collect();
        let dates = |w: When| redate(&list, &all, &w, 2072).into_iter().map(|m| m.game_date.unwrap()).collect::<Vec<_>>();
        assert_eq!(dates(when("Week 12, 2072", "22:10", "5")), ["Week 12, 2072, 22:10", "Week 12, 2072, 22:15", "Week 12, 2072, 22:20"]);
        assert_eq!(dates(when("Week 10, 2072", "", "")), ["Week 10, 2072", "Week 10, 2072", "Week 11, 2072 (14 Mar)"]);
        assert_eq!(dates(when("the night before", "", "")), ["the night before"; 3]);
        assert!(redate(&list, &all, &when("", "", ""), 2072).iter().all(|m| m.game_date.is_none() && m.place == Place::Same));
        // One of them alone, after the rest.
        let got = after(&t, &redate(&list, &BTreeSet::from([1]), &when("Week 14, 2072", "", ""), 2072));
        assert_eq!(ids(&got), [2, 3, 1]);
    }

    #[test]
    fn a_group_put_at_a_place_takes_its_dates() {
        let t = thread(&[Some("1 Mar 2072, 10:00"), Some("1 Mar 2072, 10:30"), Some("5 Mar 2072, 8:00"), Some("5 Mar 2072, 8:10"), Some("5 Mar 2072, 9:30")]);
        let list: Vec<&Message> = t.iter().collect();
        let got = after(&t, &put(&list, &BTreeSet::from([3, 4, 5]), Some(2), 2072));
        assert_eq!(ids(&got), [1, 3, 4, 5, 2]);
        assert_eq!([&got[1].1, &got[2].1, &got[3].1], ["1 Mar 2072, 10:00", "1 Mar 2072, 10:10", "1 Mar 2072, 10:30"], "not after what follows");
        // Dates that fit stay.
        let got = after(&t, &put(&list, &BTreeSet::from([4]), None, 2072));
        assert_eq!(got[4], (4, "5 Mar 2072, 09:30".into()));
        let got = after(&t, &put(&list, &BTreeSet::from([3]), Some(5), 2072));
        assert_eq!(got[3], (3, "5 Mar 2072, 08:10".into()));
        let got = after(&t, &put(&list, &BTreeSet::from([2]), Some(3), 2072));
        assert_eq!(got[1], (2, "1 Mar 2072, 10:30".into()));
        let got = after(&t, &put(&list, &BTreeSet::from([4, 5]), Some(1), 2072));
        assert_eq!((ids(&got), &got[0].1, &got[1].1), (vec![4, 5, 1, 2, 3], &"1 Mar 2072, 08:40".to_owned(), &"1 Mar 2072, 10:00".to_owned()));
        // Among live ones: by the real clock.
        let t = thread(&[None, None, Some("5 Mar 2072")]);
        let list: Vec<&Message> = t.iter().collect();
        let m = put(&list, &BTreeSet::from([3]), Some(2), 2072);
        assert_eq!((m[0].game_date.as_deref(), m[0].at), (None, Some(t[0].at)));
    }
}
