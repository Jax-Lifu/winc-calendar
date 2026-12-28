use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{Value, json};

use crate::canvas_draw::CANVAS_LOGICAL_HEIGHT;
use crate::config::{BadgeStyle, EffectiveConfig, WeekStart};

pub const SVG_WIDTH: i32 = 280;
pub const SVG_HEIGHT: i32 = 240;
const HEADER_HEIGHT: i32 = 28;
const CELL_WIDTH: i32 = 40;
const CELL_HEIGHT: i32 = 35;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCreate {
    pub date: NaiveDate,
    pub target_path: PathBuf,
    pub template: (String, Option<String>),
}

#[derive(Debug, Clone)]
pub struct CalendarRenderContext<'a> {
    pub year: i32,
    pub month: u32,
    pub today: NaiveDate,
    pub active_date: Option<NaiveDate>,
    pub selected_date: Option<NaiveDate>,
    pub pending_create: Option<&'a PendingCreate>,
    pub selected_template_idx: usize,
    pub badge_style: BadgeStyle,
    pub use_canvas: bool,
    pub workspace: Option<&'a Path>,
    pub remote_workspace: bool,
    pub config: &'a EffectiveConfig,
    pub day_files: &'a HashMap<NaiveDate, Vec<PathBuf>>,
    pub zh: bool,
}

pub fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    let new_year = total.div_euclid(12);
    let new_month = (total.rem_euclid(12) + 1) as u32;
    (new_year, new_month)
}

pub fn grid_dates(year: i32, month: u32, week_starts_on: WeekStart) -> Vec<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid first of month");
    let offset = match week_starts_on {
        WeekStart::Monday => first.weekday().num_days_from_monday() as i64,
        WeekStart::Sunday => first.weekday().num_days_from_sunday() as i64,
    };
    let start = first - Duration::days(offset);
    (0..42).map(|i| start + Duration::days(i)).collect()
}

pub fn render_nodes(ctx: &CalendarRenderContext<'_>) -> Vec<Value> {
    let mut nodes = Vec::new();

    if ctx.remote_workspace {
        nodes.push(json!({
            "type": "heading",
            "text": if ctx.zh { "日历日记" } else { "Daily Calendar" }
        }));
        nodes.push(json!({
            "type": "text",
            "muted": true,
            "text": if ctx.zh {
                "当前工作区位于远程 SSH 主机，暂仅支持本地工作区。"
            } else {
                "Remote SSH workspaces are not supported yet; open a local folder to use Daily Calendar."
            }
        }));
        return nodes;
    }

    let Some(ws) = ctx.workspace else {
        nodes.push(json!({
            "type": "heading",
            "text": if ctx.zh { "日历日记" } else { "Daily Calendar" }
        }));
        nodes.push(json!({
            "type": "text",
            "muted": true,
            "text": if ctx.zh {
                "请先在 Winc 中打开一个本地笔记或项目文件夹。"
            } else {
                "Open a local folder in Winc to browse and create daily files."
            }
        }));
        return nodes;
    };

    // Month heading + navigation buttons
    let month_title = if ctx.zh {
        format!("{} 年 {:02} 月", ctx.year, ctx.month)
    } else {
        format!("{} {}", month_name_en(ctx.month), ctx.year)
    };
    nodes.push(json!({
        "type": "heading",
        "text": month_title
    }));

    let next_disabled = !ctx.config.allow_future_dates
        && (ctx.year, ctx.month) >= (ctx.today.year(), ctx.today.month());

    let badge_toggle_text = match ctx.badge_style {
        BadgeStyle::Dot => "●",
        BadgeStyle::Count => "#",
    };
    let badge_toggle_tip = match (ctx.badge_style, ctx.zh) {
        (BadgeStyle::Dot, true) => "当前标记：绿标（点击切换为小号数字）",
        (BadgeStyle::Count, true) => "当前标记：文件数量（点击切换为绿标）",
        (BadgeStyle::Dot, false) => "Badge: green dot (click to switch to file count)",
        (BadgeStyle::Count, false) => "Badge: file count (click to switch to green dot)",
    };

    nodes.push(json!({
        "type": "box",
        "id": "nav",
        "direction": "row",
        "gap": 6,
        "children": [
            {
                "type": "button",
                "id": "nav:prev",
                "text": "‹",
                "tooltip": if ctx.zh { "上个月" } else { "Previous month" }
            },
            {
                "type": "button",
                "id": "nav:today",
                "text": if ctx.zh { "今天" } else { "Today" },
                "primary": true,
                "tooltip": if ctx.zh { "跳到本月并打开或新建今天的文件" } else { "Jump to today and open or create today's file" }
            },
            {
                "type": "button",
                "id": "nav:next",
                "text": "›",
                "disabled": next_disabled,
                "tooltip": if next_disabled {
                    if ctx.zh { "已默认禁止选择未来日期" } else { "Future dates are disabled" }
                } else if ctx.zh {
                    "下个月"
                } else {
                    "Next month"
                }
            },
            {
                "type": "button",
                "id": "nav:badge",
                "text": badge_toggle_text,
                "tooltip": badge_toggle_tip
            },
            {
                "type": "button",
                "id": "nav:refresh",
                "text": if ctx.zh { "刷新" } else { "Refresh" },
                "icon": "winc:refresh",
                "compact": true,
                "tooltip": if ctx.zh { "刷新文件统计与模板列表" } else { "Refresh file badges and template list" }
            }
        ]
    }));

    // Template selector dropdown
    let default_ext = ctx.config.default_extension();
    let template_options: Vec<String> = ctx
        .config
        .templates
        .iter()
        .map(|t| t.display_label(&default_ext))
        .collect();
    let active_tpl_idx = ctx
        .selected_template_idx
        .min(ctx.config.templates.len().saturating_sub(1));
    let active_tpl = ctx.config.template_at(active_tpl_idx);

    nodes.push(json!({
        "type": "select",
        "id": "template:select",
        "compact": true,
        "icon": "winc:document",
        "tooltip": if ctx.zh {
            format!("当前新建模板：{}", active_tpl.display_label(&default_ext))
        } else {
            format!("Active template: {}", active_tpl.display_label(&default_ext))
        },
        "options": template_options,
        "value": active_tpl_idx
    }));

    // Calendar grid: interactive canvas (supports left + right click) or SVG fallback
    if ctx.use_canvas {
        nodes.push(json!({
            "type": "canvas",
            "id": "calendar:canvas",
            "version": 1,
            "formats": ["rgbaFile", "rgbaBase64"],
            "height": CANVAS_LOGICAL_HEIGHT,
            "hover": true,
            "label": if ctx.zh {
                format!("{month_title} 日历（左键打开或新建，右键按当前模板新建）")
            } else {
                format!("{month_title} calendar (left-click open/create, right-click new from template)")
            }
        }));
    } else {
        let dates = grid_dates(ctx.year, ctx.month, ctx.config.week_starts_on);
        let (svg_source, hotspots) = build_calendar_svg(ctx, &dates, active_tpl);
        nodes.push(json!({
            "type": "svg",
            "id": "calendar:grid",
            "source": svg_source,
            "width": SVG_WIDTH,
            "height": SVG_HEIGHT,
            "alt": month_title,
            "hotspots": hotspots
        }));
    }

    // Inline create confirmation card (when confirmBeforeCreate is enabled)
    if let Some(pending) = ctx.pending_create {
        let rel_display = pending
            .target_path
            .strip_prefix(ws)
            .unwrap_or(&pending.target_path)
            .to_string_lossy()
            .replace('\\', "/");
        let prompt_text = if ctx.zh {
            format!("使用「{}」新建 {}：", active_tpl.name, rel_display)
        } else {
            format!("Create {} with \"{}\":", rel_display, active_tpl.name)
        };
        nodes.push(json!({
            "type": "box",
            "id": "confirm:card",
            "style": "card",
            "gap": 8,
            "children": [
                {
                    "type": "text",
                    "text": prompt_text
                },
                {
                    "type": "box",
                    "direction": "row",
                    "gap": 6,
                    "children": [
                        {
                            "type": "button",
                            "id": "confirm:create",
                            "text": if ctx.zh { "创建并打开" } else { "Create & Open" },
                            "primary": true
                        },
                        {
                            "type": "button",
                            "id": "confirm:cancel",
                            "text": if ctx.zh { "取消" } else { "Cancel" }
                        }
                    ]
                }
            ]
        }));
    } else if let Some(sel_date) = ctx.selected_date {
        let files = ctx
            .day_files
            .get(&sel_date)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if files.len() > 1 {
            let mut card_children: Vec<Value> = Vec::new();
            let card_header = if ctx.zh {
                format!("{}（{} 个文件）", sel_date.format("%Y-%m-%d"), files.len())
            } else {
                format!("{} ({} files)", sel_date.format("%Y-%m-%d"), files.len())
            };
            card_children.push(json!({
                "type": "text",
                "text": card_header
            }));

            for (idx, path) in files.iter().enumerate() {
                let label = path
                    .strip_prefix(ws)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/");
                card_children.push(json!({
                    "type": "button",
                    "id": format!("file:open:{idx}"),
                    "text": label,
                    "icon": "winc:file",
                    "tooltip": if ctx.zh { "点击打开文件" } else { "Click to open file" }
                }));
            }

            nodes.push(json!({
                "type": "box",
                "id": "day:files",
                "style": "card",
                "gap": 6,
                "children": card_children
            }));
        }
    }

    nodes.push(json!({ "type": "separator" }));

    // Informative footer
    let folder_display = if ctx.config.daily_folder.is_empty() {
        if ctx.zh {
            "工作区根目录"
        } else {
            "workspace root"
        }
    } else {
        ctx.config.daily_folder.as_str()
    };
    let source_suffix = if ctx.config.from_obsidian {
        if ctx.zh {
            "（.obsidian）"
        } else {
            " (.obsidian)"
        }
    } else {
        ""
    };
    let interaction_hint = if ctx.use_canvas {
        if ctx.zh {
            "左键打开/新建 · 右键按当前模板新建"
        } else {
            "Left-click open/create · Right-click new from template"
        }
    } else if ctx.zh {
        "点击日期打开或新建文件"
    } else {
        "Click a date to open or create"
    };
    let info_line = if ctx.zh {
        format!(
            "{}\n目录：{} · 格式：{}{}",
            interaction_hint, folder_display, ctx.config.date_format, source_suffix
        )
    } else {
        format!(
            "{}\nFolder: {} · Format: {}{}",
            interaction_hint, folder_display, ctx.config.date_format, source_suffix
        )
    };
    nodes.push(json!({
        "type": "text",
        "muted": true,
        "text": info_line
    }));

    nodes
}

fn build_calendar_svg(
    ctx: &CalendarRenderContext<'_>,
    dates: &[NaiveDate],
    active_tpl: &crate::config::TemplateEntry,
) -> (String, Vec<Value>) {
    let mut svg = String::with_capacity(7168);
    svg.push_str(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {SVG_WIDTH} {SVG_HEIGHT}" width="{SVG_WIDTH}" height="{SVG_HEIGHT}">"#
    ));

    let headers: [&str; 7] = match (ctx.config.week_starts_on, ctx.zh) {
        (WeekStart::Monday, true) => ["一", "二", "三", "四", "五", "六", "日"],
        (WeekStart::Sunday, true) => ["日", "一", "二", "三", "四", "五", "六"],
        (WeekStart::Monday, false) => ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
        (WeekStart::Sunday, false) => ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
    };

    for (col, label) in headers.iter().enumerate() {
        let cx = (col as i32) * CELL_WIDTH + CELL_WIDTH / 2;
        svg.push_str(&format!(
            r#"<text x="{cx}" y="17" text-anchor="middle" font-size="11" font-family="-apple-system, BlinkMacSystemFont, sans-serif" fill="currentColor" fill-opacity="0.55">{label}</text>"#
        ));
    }

    svg.push_str(&format!(
        r#"<line x1="6" y1="{y}" x2="{x2}" y2="{y}" stroke="currentColor" stroke-opacity="0.12" stroke-width="1"/>"#,
        y = HEADER_HEIGHT - 2,
        x2 = SVG_WIDTH - 6
    ));

    let mut hotspots = Vec::with_capacity(dates.len());

    for (idx, &date) in dates.iter().enumerate() {
        let row = (idx / 7) as i32;
        let col = (idx % 7) as i32;
        let x = col * CELL_WIDTH;
        let y = HEADER_HEIGHT + row * CELL_HEIGHT;
        let cx = x + CELL_WIDTH / 2;
        let cy = y + 17;

        let in_month = date.year() == ctx.year && date.month() == ctx.month;
        let is_future = date > ctx.today && !ctx.config.allow_future_dates;
        let is_today = date == ctx.today;
        let is_active = ctx.active_date == Some(date);
        let is_selected = ctx.selected_date == Some(date);
        let is_pending = ctx.pending_create.is_some_and(|p| p.date == date);
        let file_count = ctx.day_files.get(&date).map_or(0, Vec::len);

        if is_today {
            svg.push_str(&format!(
                r##"<rect x="{rx}" y="{ry}" width="34" height="31" rx="7" fill="#3b82f6" fill-opacity="0.18"/>"##,
                rx = x + 3,
                ry = y + 2
            ));
        }
        if is_pending {
            svg.push_str(&format!(
                r##"<rect x="{rx}" y="{ry}" width="34" height="31" rx="7" fill="#f59e0b" fill-opacity="0.14" stroke="#f59e0b" stroke-width="1.2"/>"##,
                rx = x + 3,
                ry = y + 2
            ));
        } else if is_active || is_selected {
            svg.push_str(&format!(
                r##"<rect x="{rx}" y="{ry}" width="34" height="31" rx="7" fill="none" stroke="#3b82f6" stroke-width="1.5"/>"##,
                rx = x + 3,
                ry = y + 2
            ));
        }

        let (fill, opacity, weight) = if is_future {
            ("currentColor", "0.22", "400")
        } else if is_today {
            ("#3b82f6", "1.0", "600")
        } else if in_month {
            (
                "currentColor",
                "0.92",
                if is_active || is_selected {
                    "600"
                } else {
                    "400"
                },
            )
        } else {
            ("currentColor", "0.32", "400")
        };

        svg.push_str(&format!(
            r#"<text x="{cx}" y="{cy}" text-anchor="middle" font-size="12" font-weight="{weight}" font-family="-apple-system, BlinkMacSystemFont, sans-serif" fill="{fill}" fill-opacity="{opacity}">{day}</text>"#,
            day = date.day()
        ));

        if file_count > 0 {
            let badge_opacity = if is_future {
                "0.30"
            } else if in_month || is_today {
                "0.95"
            } else {
                "0.42"
            };
            match ctx.badge_style {
                BadgeStyle::Dot => {
                    svg.push_str(&format!(
                        r##"<circle cx="{cx}" cy="{dy}" r="2.4" fill="#22c55e" fill-opacity="{badge_opacity}"/>"##,
                        dy = y + 27
                    ));
                }
                BadgeStyle::Count => {
                    let count_text = if file_count > 99 {
                        "99+".to_string()
                    } else {
                        file_count.to_string()
                    };
                    svg.push_str(&format!(
                        r##"<text x="{cx}" y="{dy}" text-anchor="middle" font-size="8.5" font-weight="600" font-family="-apple-system, BlinkMacSystemFont, sans-serif" fill="#22c55e" fill-opacity="{badge_opacity}">{count_text}</text>"##,
                        dy = y + 29
                    ));
                }
            }
        }

        let date_str = date.format("%Y-%m-%d").to_string();
        if is_future {
            let tooltip = if ctx.zh {
                format!("{date_str} · 未来日期不可选")
            } else {
                format!("{date_str} · Future date disabled")
            };
            hotspots.push(json!({
                "x": x + 2,
                "y": y + 2,
                "w": CELL_WIDTH - 4,
                "h": CELL_HEIGHT - 4,
                "tooltip": tooltip
            }));
        } else {
            let tooltip = if ctx.zh {
                match file_count {
                    0 => format!("{date_str} · 点击用「{}」新建", active_tpl.name),
                    1 => format!("{date_str} · 1 个文件（点击打开）"),
                    n => format!("{date_str} · {n} 个文件（点击打开并查看列表）"),
                }
            } else {
                match file_count {
                    0 => format!("{date_str} · Create with \"{}\"", active_tpl.name),
                    1 => format!("{date_str} · 1 file (click to open)"),
                    n => format!("{date_str} · {n} files (click to open & view)"),
                }
            };
            hotspots.push(json!({
                "x": x + 2,
                "y": y + 2,
                "w": CELL_WIDTH - 4,
                "h": CELL_HEIGHT - 4,
                "id": format!("day:{date_str}"),
                "tooltip": tooltip
            }));
        }
    }

    svg.push_str("</svg>");
    (svg, hotspots)
}

fn month_name_en(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PluginSettings;

    #[test]
    fn shift_month_handles_year_boundaries() {
        assert_eq!(shift_month(2026, 1, -1), (2025, 12));
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2026, 6, -6), (2025, 12));
    }

    #[test]
    fn grid_starts_on_requested_weekday() {
        let mon_grid = grid_dates(2026, 12, WeekStart::Monday);
        assert_eq!(mon_grid.len(), 42);
        assert_eq!(mon_grid[0], NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());

        let sun_grid = grid_dates(2026, 12, WeekStart::Sunday);
        assert_eq!(sun_grid.len(), 42);
        assert_eq!(sun_grid[0], NaiveDate::from_ymd_opt(2026, 11, 29).unwrap());
    }

    #[test]
    fn renders_green_dot_and_small_count_badges_and_disables_future_hotspots() {
        let cfg = EffectiveConfig::resolve(&PluginSettings::default(), None, true);
        let d28 = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let mut day_files = HashMap::new();
        day_files.insert(
            d28,
            vec![
                PathBuf::from("/ws/calendar/2026-12-28.md"),
                PathBuf::from("/ws/calendar/2026-12-28.sql"),
                PathBuf::from("/ws/calendar/2026-12-28-meeting.md"),
            ],
        );

        let ctx_dot = CalendarRenderContext {
            year: 2026,
            month: 12,
            today: d28,
            active_date: None,
            selected_date: None,
            pending_create: None,
            selected_template_idx: 0,
            badge_style: BadgeStyle::Dot,
            use_canvas: false,
            workspace: Some(Path::new("/ws")),
            remote_workspace: false,
            config: &cfg,
            day_files: &day_files,
            zh: true,
        };
        let dot_nodes = render_nodes(&ctx_dot);
        let svg_node = dot_nodes.iter().find(|n| n["type"] == "svg").unwrap();
        let dot_svg = svg_node["source"].as_str().unwrap();
        assert!(dot_svg.contains(r##"fill="#22c55e""##));
        assert!(dot_svg.contains("<circle"));
        // Future date 2026-12-29 must NOT have a clickable id
        let hotspots = svg_node["hotspots"].as_array().unwrap();
        assert!(
            hotspots
                .iter()
                .all(|h| h.get("id").and_then(Value::as_str) != Some("day:2026-12-29"))
        );

        let ctx_count = CalendarRenderContext {
            badge_style: BadgeStyle::Count,
            ..ctx_dot
        };
        let count_nodes = render_nodes(&ctx_count);
        let count_svg = count_nodes.iter().find(|n| n["type"] == "svg").unwrap()["source"]
            .as_str()
            .unwrap();
        assert!(count_svg.contains(r##"font-size="8.5""##));
        assert!(count_svg.contains(">3</text>"));
        assert!(!count_svg.contains("<circle"));
    }
}
