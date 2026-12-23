//! Career calendar (`CalendarWeek`, `IsoWeekCalendar`): in-game weeks with
//! notes, saved as `<calendar><week>`.

use crate::character::Character;
use crate::items::new_guid;
use crate::xml::Element;

#[derive(Debug, Clone, PartialEq)]
pub struct Week {
    pub guid: String,
    pub year: i32,
    /// ISO week number, 1..=52 or 53.
    pub week: i32,
    pub notes: String,
}

impl Week {
    fn from_xml(e: &Element) -> Week {
        Week { guid: e.get("guid"), year: e.get_i32("year").unwrap_or(2072), week: e.get_i32("week").unwrap_or(1), notes: e.get("notes") }
    }

    fn to_xml(&self) -> Element {
        let mut e = Element::new("week");
        e.push(Element::with_text("guid", self.guid.clone()));
        e.push(Element::with_text("year", self.year.to_string()));
        e.push(Element::with_text("week", self.week.to_string()));
        e.push(Element::with_text("notes", self.notes.clone()));
        e.push(Element::with_text("notesColor", "Black"));
        e
    }

    /// Monday of the week as (year, month, day).
    pub fn monday(&self) -> (i32, u32, u32) {
        iso_week_start(self.year, self.week)
    }

    /// "Week 12, 2072 (21 Mar)".
    pub fn label(&self) -> String {
        let (_, m, d) = self.monday();
        format!("Week {}, {} ({d} {})", self.week, self.year, month(m))
    }

    /// Its days: "21 to 27 Mar 2072", "28 Mar to 3 Apr 2072", "28 Dec 2071
    /// to 3 Jan 2072".
    pub fn days(&self) -> String {
        let (y1, m1, d1) = self.monday();
        let (y2, m2, d2) = civil_from_days(days_from_civil(y1, m1, d1) + 6);
        let end = format!("{d2} {} {y2}", month(m2));
        if y1 != y2 {
            format!("{d1} {} {y1} to {end}", month(m1))
        } else if m1 != m2 {
            format!("{d1} {} to {end}", month(m1))
        } else {
            format!("{d1} to {end}")
        }
    }
}

fn month(m: u32) -> &'static str {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    MONTHS[(m as usize).saturating_sub(1).min(11)]
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(if m <= 2 { y - 1 } else { y });
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// Weekday of a day number, Monday = 0.
fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

/// Monday of ISO week `week` in `year`.
pub fn iso_week_start(year: i32, week: i32) -> (i32, u32, u32) {
    let jan4 = days_from_civil(year, 1, 4);
    let week1_monday = jan4 - weekday(jan4);
    civil_from_days(week1_monday + i64::from(week - 1) * 7)
}

/// ISO years have 53 weeks when they start on a Thursday, or on a
/// Wednesday in a leap year (`IsYearLongYear`).
pub fn weeks_in_year(year: i32) -> i32 {
    let p = |y: i32| -> i64 { (i64::from(y) + i64::from(y).div_euclid(4) - i64::from(y).div_euclid(100) + i64::from(y).div_euclid(400)).rem_euclid(7) };
    if p(year) == 4 || p(year - 1) == 3 {
        53
    } else {
        52
    }
}

/// The weeks of the calendar, the latest last (a file may keep them in
/// any order).
pub fn weeks(ch: &Character) -> Vec<Week> {
    let mut all: Vec<Week> = ch.items("calendar", "week").into_iter().map(Week::from_xml).collect();
    all.sort_by_key(|w| (w.year, w.week));
    all
}

/// Add the week after the latest one, or the given start week when the
/// calendar is empty (`SelectCalendarStart`, default 2072 week 1).
pub fn add_next_week(ch: &mut Character, start: Option<(i32, i32)>) -> Week {
    let all = weeks(ch);
    let (year, week) = match all.iter().max_by_key(|w| (w.year, w.week)) {
        Some(last) if last.week >= weeks_in_year(last.year) => (last.year + 1, 1),
        Some(last) => (last.year, last.week + 1),
        None => start.unwrap_or((2072, 1)),
    };
    let w = Week { guid: new_guid(), year, week, notes: String::new() };
    ch.items_mut("calendar").push(w.to_xml());
    w
}

/// Add one week by its date. An error for a week that does not exist or
/// is in the calendar already.
pub fn add_week_at(ch: &mut Character, year: i32, week: i32) -> Result<Week, String> {
    if !(1..=9999).contains(&year) || !(1..=weeks_in_year(year)).contains(&week) {
        return Err(format!("There is no week {week} in {year}"));
    }
    if weeks(ch).iter().any(|w| (w.year, w.week) == (year, week)) {
        return Err(format!("Week {week} of {year} is in the calendar already"));
    }
    let w = Week { guid: new_guid(), year, week, notes: String::new() };
    ch.items_mut("calendar").push(w.to_xml());
    Ok(w)
}

pub fn set_notes(ch: &mut Character, guid: &str, notes: &str) -> bool {
    let Some(cal) = ch.doc.child_mut("calendar") else { return false };
    match cal.elements_mut().find(|e| e.get_eq_ignore_case("guid", guid)) {
        Some(e) => {
            e.set_child_text("notes", notes);
            ch.dirty = true;
            true
        }
        None => false,
    }
}

pub fn remove_week(ch: &mut Character, guid: &str) -> bool {
    ch.remove_item("calendar", guid)
}

/// How a day is written, so that one worked out from it looks the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayStyle {
    /// "Week 12, 2072 (24 Mar)": the calendar's own, the day in brackets.
    Week,
    /// "24 Mar 2072", or without its year.
    DayMonth { year: bool },
    /// "Mar 24, 2072", or without its year.
    MonthDay { year: bool },
    /// "2072-03-24".
    Iso,
}

/// Reads a day as people write it: its number (days since 1970) and how
/// it was written. One without a year is in `year`. None: words ("the
/// night before").
pub fn read_day(text: &str, year: i32) -> Option<(i64, DayStyle)> {
    let text = text.trim();
    let iso: Vec<&str> = text.split('-').collect();
    if let [y, m, d] = iso[..] {
        if y.len() == 4 {
            return Some((real_day(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)?, DayStyle::Iso));
        }
    }
    let (head, bracket) = match text.split_once('(') {
        Some((h, b)) => (h.trim(), Some(b.trim().trim_end_matches(')'))),
        None => (text, None),
    };
    let words: Vec<&str> = head.split([' ', ',']).filter(|w| !w.is_empty()).collect();
    if words.first().is_some_and(|w| w.eq_ignore_ascii_case("week")) {
        let (n, y) = match words[1..] {
            [n] => (n.parse().ok()?, year),
            [n, y] => (n.parse().ok()?, y.parse().ok()?),
            _ => return None,
        };
        if !(1..=9999).contains(&y) || !(1..=weeks_in_year(y)).contains(&n) {
            return None;
        }
        let (my, mm, md) = iso_week_start(y, n);
        let monday = days_from_civil(my, mm, md);
        // The day in brackets, when it is one of that week's.
        let day = bracket.and_then(|b| (my..=my + 1).filter_map(|y| read_day(b, y)).map(|d| d.0).find(|d| (monday..monday + 7).contains(d)));
        return Some((day.unwrap_or(monday), DayStyle::Week));
    }
    if bracket.is_some() {
        return None;
    }
    let (a, b, y) = match words[..] {
        [a, b] => (a, b, None),
        [a, b, y] => (a, b, Some(y.parse::<i32>().ok()?)),
        _ => return None,
    };
    let of_month = |w: &str| {
        const LONG: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
        let w = w.trim_end_matches('.').to_lowercase();
        (w.len() >= 3).then(|| LONG.iter().position(|m| m.starts_with(&w))).flatten().map(|i| i as u32 + 1)
    };
    let of_day = |w: &str| w.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '.').parse::<u32>().ok();
    let (m, d, style) = match (of_month(a), of_month(b)) {
        (None, Some(m)) => (m, of_day(a)?, DayStyle::DayMonth { year: y.is_some() }),
        (Some(m), None) => (m, of_day(b)?, DayStyle::MonthDay { year: y.is_some() }),
        _ => return None,
    };
    Some((real_day(y.unwrap_or(year), m, d)?, style))
}

/// A day number's year, month and day.
pub fn day_parts(day: i64) -> (i32, u32, u32) {
    civil_from_days(day)
}

/// The number of a day that exists.
pub fn day_number(y: i32, m: u32, d: u32) -> Option<i64> {
    real_day(y, m, d)
}

/// A day number's weekday, Monday = 0.
pub fn day_of_week(day: i64) -> usize {
    weekday(day) as usize
}

/// The year and number of the week a day is in.
pub fn week_of(day: i64) -> (i32, i32) {
    let monday = day - weekday(day);
    // (The year of a week is its Thursday's.)
    let (year, ..) = civil_from_days(monday + 3);
    let (y, m, d) = iso_week_start(year, 1);
    (year, ((monday - days_from_civil(y, m, d)) / 7 + 1) as i32)
}

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// "18 Mar 2080, 19:04" for in-game seconds (since 1970, no time zone).
pub fn stamp(secs: i64) -> String {
    let min = secs.rem_euclid(86_400) / 60;
    format!("{}, {:02}:{:02}", write_day(secs.div_euclid(86_400), DayStyle::DayMonth { year: true }), min / 60, min % 60)
}

/// The number of a day that exists.
fn real_day(y: i32, m: u32, d: u32) -> Option<i64> {
    if !(1..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let n = days_from_civil(y, m, d);
    (civil_from_days(n) == (y, m, d)).then_some(n)
}

/// Day number `day` in words, as [`read_day`] reads them.
pub fn write_day(day: i64, style: DayStyle) -> String {
    let (y, m, d) = civil_from_days(day);
    match style {
        DayStyle::Week => {
            let (year, week) = week_of(day);
            format!("Week {week}, {year} ({d} {})", month(m))
        }
        DayStyle::DayMonth { year: true } => format!("{d} {} {y}", month(m)),
        DayStyle::DayMonth { year: false } => format!("{d} {}", month(m)),
        DayStyle::MonthDay { year: true } => format!("{} {d}, {y}", month(m)),
        DayStyle::MonthDay { year: false } => format!("{} {d}", month(m)),
        DayStyle::Iso => format!("{y:04}-{m:02}-{d:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_read_and_written_the_same() {
        for t in ["Week 12, 2072 (21 Mar)", "Week 12, 2072 (24 Mar)", "Week 1, 2026 (31 Dec)", "Week 1, 2026 (2 Jan)", "Week 53, 2020 (3 Jan)", "24 Mar 2072", "Mar 24, 2072", "24 Mar", "Mar 24", "2072-03-24"] {
            let (d, s) = read_day(t, 2072).unwrap_or_else(|| panic!("{t}"));
            assert_eq!(write_day(d, s), t);
        }
        let day = |t| read_day(t, 2072).map(|d| d.0);
        assert_eq!(day("Week 12, 2072 (21 Mar)"), day("21st March, 2072"));
        assert_eq!(day("week 12"), day("Week 12, 2072 (Mar 21)"));
        // A day earlier than a week's Monday is in the week before.
        assert_eq!(write_day(day("Week 12, 2072").unwrap() - 1, DayStyle::Week), "Week 11, 2072 (20 Mar)");
        for t in ["", "the night before", "31 Feb 2072", "Week 60, 2072", "12", "Friday 12"] {
            assert_eq!(read_day(t, 2072), None, "{t}");
        }
    }

    #[test]
    fn iso_weeks() {
        assert_eq!(iso_week_start(2072, 1), (2072, 1, 4));
        assert_eq!(iso_week_start(2026, 1), (2025, 12, 29));
        assert_eq!(weeks_in_year(2026), 53);
        assert_eq!(weeks_in_year(2025), 52);
        assert_eq!(weeks_in_year(2020), 53);
    }

    #[test]
    fn add_and_roll_over() {
        let mut ch = Character::from_str("<character><name>x</name></character>").unwrap();
        let w = add_next_week(&mut ch, Some((2075, 52)));
        assert_eq!((w.year, w.week), (2075, 52));
        let w = add_next_week(&mut ch, None);
        // 2075 has 52 ISO weeks.
        assert_eq!((w.year, w.week), (2076, 1));
        assert!(set_notes(&mut ch, &w.guid, "Run in Redmond"));
        assert_eq!(weeks(&ch)[1].notes, "Run in Redmond");
        // By date: once only, and only weeks there are.
        assert!(add_week_at(&mut ch, 2076, 1).is_err());
        assert!(add_week_at(&mut ch, 2075, 53).is_err());
        assert_eq!(add_week_at(&mut ch, 2080, 12).unwrap().days(), "18 to 24 Mar 2080");
        assert_eq!(add_next_week(&mut ch, None).days(), "25 to 31 Mar 2080");
        assert_eq!(add_week_at(&mut ch, 2020, 53).unwrap().days(), "28 Dec 2020 to 3 Jan 2021");
    }
}
