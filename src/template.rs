use chrono::{Datelike, NaiveDate, NaiveTime, Timelike, Weekday};

pub const DEFAULT_TEMPLATE_ZH: &str = "\
---
date: {{date:YYYY-MM-DD}}
---

# {{date:YYYY-MM-DD}}

";

pub const DEFAULT_TEMPLATE_EN: &str = "\
---
date: {{date:YYYY-MM-DD}}
---

# {{date:YYYY-MM-DD}}

";

pub fn default_template(zh: bool) -> &'static str {
    if zh {
        DEFAULT_TEMPLATE_ZH
    } else {
        DEFAULT_TEMPLATE_EN
    }
}

/// Format a date/time with Moment.js-style tokens commonly used by Obsidian.
/// Supports literal escapes `[...]` and tokens:
/// YYYY, YY, MM, M, DD, D, dddd, ddd, HH, H, mm, m, ss, s.
pub fn format_moment(pattern: &str, date: NaiveDate, time: NaiveTime, zh: bool) -> String {
    let mut out = String::with_capacity(pattern.len() + 8);
    let mut rest = pattern;

    while !rest.is_empty() {
        if let Some(after_open) = rest.strip_prefix('[')
            && let Some(close_idx) = after_open.find(']')
        {
            out.push_str(&after_open[..close_idx]);
            rest = &after_open[close_idx + 1..];
            continue;
        }

        if let Some(next) = rest.strip_prefix("YYYY") {
            out.push_str(&format!("{:04}", date.year()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix("YY") {
            out.push_str(&format!("{:02}", date.year().rem_euclid(100)));
            rest = next;
        } else if let Some(next) = rest.strip_prefix("MM") {
            out.push_str(&format!("{:02}", date.month()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix('M') {
            out.push_str(&format!("{}", date.month()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix("DD") {
            out.push_str(&format!("{:02}", date.day()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix('D') {
            out.push_str(&format!("{}", date.day()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix("dddd") {
            out.push_str(weekday_long(date.weekday(), zh));
            rest = next;
        } else if let Some(next) = rest.strip_prefix("ddd") {
            out.push_str(weekday_short(date.weekday(), zh));
            rest = next;
        } else if let Some(next) = rest.strip_prefix("HH") {
            out.push_str(&format!("{:02}", time.hour()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix('H') {
            out.push_str(&format!("{}", time.hour()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix("mm") {
            out.push_str(&format!("{:02}", time.minute()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix('m') {
            out.push_str(&format!("{}", time.minute()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix("ss") {
            out.push_str(&format!("{:02}", time.second()));
            rest = next;
        } else if let Some(next) = rest.strip_prefix('s') {
            out.push_str(&format!("{}", time.second()));
            rest = next;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }

    out
}

/// Format a date pattern used for file paths (e.g. `YYYY/MM/DD-meeting.md`, `YYYY-M-D`).
/// Unlike full Moment time formatting, this never mangles English words or extensions
/// like `meeting`, `summary`, `Draft`, `.md`, or `.sql`.
pub fn format_path_date(pattern: &str, date: NaiveDate, zh: bool) -> String {
    let mut out = String::with_capacity(pattern.len() + 8);
    let bytes = pattern.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let rest = &pattern[i..];

        if let Some(after_open) = rest.strip_prefix('[')
            && let Some(close_idx) = after_open.find(']')
        {
            out.push_str(&after_open[..close_idx]);
            i += 1 + close_idx + 1;
            continue;
        }

        let prev_alpha = i > 0 && bytes[i - 1].is_ascii_alphabetic();

        if rest.starts_with("YYYY") {
            out.push_str(&format!("{:04}", date.year()));
            i += 4;
        } else if rest.starts_with("YY") {
            out.push_str(&format!("{:02}", date.year().rem_euclid(100)));
            i += 2;
        } else if rest.starts_with("MM") {
            out.push_str(&format!("{:02}", date.month()));
            i += 2;
        } else if rest.starts_with("DD") {
            out.push_str(&format!("{:02}", date.day()));
            i += 2;
        } else if rest.starts_with("dddd")
            && !prev_alpha
            && !bytes.get(i + 4).is_some_and(u8::is_ascii_alphabetic)
        {
            out.push_str(weekday_long(date.weekday(), zh));
            i += 4;
        } else if rest.starts_with("ddd")
            && !prev_alpha
            && !bytes.get(i + 3).is_some_and(u8::is_ascii_alphabetic)
        {
            out.push_str(weekday_short(date.weekday(), zh));
            i += 3;
        } else if rest.starts_with('M')
            && !prev_alpha
            && !bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic)
        {
            out.push_str(&format!("{}", date.month()));
            i += 1;
        } else if rest.starts_with('D')
            && !prev_alpha
            && !bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic)
        {
            out.push_str(&format!("{}", date.day()));
            i += 1;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    out
}

pub struct TemplateVars<'a> {
    pub date: NaiveDate,
    pub time: NaiveTime,
    pub title: &'a str,
    pub filename: &'a str,
    pub ext: &'a str,
    pub default_date_fmt: &'a str,
    pub default_time_fmt: &'a str,
    pub zh: bool,
}

pub fn render_template(template: &str, vars: &TemplateVars<'_>) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut rest = template;

    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };

        let expr = after_open[..end].trim();
        let replacement = if expr == "date" {
            Some(format_moment(
                vars.default_date_fmt,
                vars.date,
                vars.time,
                vars.zh,
            ))
        } else if let Some(fmt) = expr.strip_prefix("date:") {
            Some(format_moment(fmt.trim(), vars.date, vars.time, vars.zh))
        } else if expr == "time" {
            Some(format_moment(
                vars.default_time_fmt,
                vars.date,
                vars.time,
                vars.zh,
            ))
        } else if let Some(fmt) = expr.strip_prefix("time:") {
            Some(format_moment(fmt.trim(), vars.date, vars.time, vars.zh))
        } else if expr == "title" {
            Some(vars.title.to_string())
        } else if expr == "filename" {
            Some(vars.filename.to_string())
        } else if expr == "ext" {
            Some(vars.ext.to_string())
        } else {
            None
        };

        if let Some(value) = replacement {
            out.push_str(&value);
        } else {
            out.push_str(&rest[start..start + 2 + end + 2]);
        }
        rest = &after_open[end + 2..];
    }

    out.push_str(rest);
    out
}

fn weekday_long(wd: Weekday, zh: bool) -> &'static str {
    if zh {
        match wd {
            Weekday::Mon => "星期一",
            Weekday::Tue => "星期二",
            Weekday::Wed => "星期三",
            Weekday::Thu => "星期四",
            Weekday::Fri => "星期五",
            Weekday::Sat => "星期六",
            Weekday::Sun => "星期日",
        }
    } else {
        match wd {
            Weekday::Mon => "Monday",
            Weekday::Tue => "Tuesday",
            Weekday::Wed => "Wednesday",
            Weekday::Thu => "Thursday",
            Weekday::Fri => "Friday",
            Weekday::Sat => "Saturday",
            Weekday::Sun => "Sunday",
        }
    }
}

fn weekday_short(wd: Weekday, zh: bool) -> &'static str {
    if zh {
        match wd {
            Weekday::Mon => "周一",
            Weekday::Tue => "周二",
            Weekday::Wed => "周三",
            Weekday::Thu => "周四",
            Weekday::Fri => "周五",
            Weekday::Sat => "周六",
            Weekday::Sun => "周日",
        }
    } else {
        match wd {
            Weekday::Mon => "Mon",
            Weekday::Tue => "Tue",
            Weekday::Wed => "Wed",
            Weekday::Thu => "Thu",
            Weekday::Fri => "Fri",
            Weekday::Sat => "Sat",
            Weekday::Sun => "Sun",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_moment_tokens_and_escapes() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let t = NaiveTime::from_hms_opt(9, 5, 7).unwrap();
        assert_eq!(format_moment("YYYY/MM/DD", d, t, true), "2026/12/04");
        assert_eq!(format_moment("YYYY-M-D", d, t, true), "2026-12-4");
        assert_eq!(format_moment("HH:mm:ss", d, t, true), "09:05:07");
        assert_eq!(format_moment("YYYY/[Day]-DD", d, t, true), "2026/Day-04");
        assert_eq!(format_moment("dddd", d, t, true), "星期五");
    }

    #[test]
    fn renders_default_template() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let t = NaiveTime::from_hms_opt(10, 15, 0).unwrap();
        let rendered = render_template(
            DEFAULT_TEMPLATE_ZH,
            &TemplateVars {
                date: d,
                time: t,
                title: "04",
                filename: "04.md",
                ext: "md",
                default_date_fmt: "YYYY-MM-DD",
                default_time_fmt: "HH:mm",
                zh: true,
            },
        );
        assert!(rendered.contains("date: 2026-12-04"));
        assert!(rendered.contains("# 2026-12-04"));
    }

    #[test]
    fn format_path_date_preserves_words_and_supports_single_letter_tokens() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(
            format_path_date("YYYY/MM/DD-Meeting", d, true),
            "2026/12/04-Meeting"
        );
        assert_eq!(
            format_path_date("YYYY/MM/DD-Draft-summary", d, true),
            "2026/12/04-Draft-summary"
        );
        assert_eq!(format_path_date("YYYY-M-D", d, true), "2026-12-4");
    }

    #[test]
    fn renders_non_note_template_with_filename_and_ext() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let t = NaiveTime::from_hms_opt(14, 30, 0).unwrap();
        let tpl = "-- File: {{filename}} ({{ext}}) Title={{title}} Date={{date}} Time={{time}} Keep={{unknown}}";
        let rendered = render_template(
            tpl,
            &TemplateVars {
                date: d,
                time: t,
                title: "28-query",
                filename: "28-query.sql",
                ext: "sql",
                default_date_fmt: "YYYY-MM-DD",
                default_time_fmt: "HH:mm",
                zh: true,
            },
        );
        assert_eq!(
            rendered,
            "-- File: 28-query.sql (sql) Title=28-query Date=2026-12-28 Time=14:30 Keep={{unknown}}"
        );
    }
}
