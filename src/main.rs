mod calendar;
mod canvas_draw;
mod config;
mod template;

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use chrono::{Datelike, Duration, Local, NaiveDate};
use serde_json::{Value, json};

use crate::calendar::{
    CalendarRenderContext, PendingCreate, grid_dates, render_nodes, shift_month,
};
use crate::canvas_draw::{
    CanvasDrawParams, MAX_CANVAS_DIMENSION, encode_base64, hit_test_date, render_canvas_rgba,
};
use crate::config::{BadgeStyle, EffectiveConfig, PluginSettings, TemplateEntry, TemplateSource};
use crate::template::{TemplateVars, default_template, render_template};

struct HostOut<W: Write> {
    writer: BufWriter<W>,
    next_id: i64,
}

impl<W: Write> HostOut<W> {
    fn new(writer: W) -> Self {
        Self {
            writer: BufWriter::new(writer),
            next_id: 1,
        }
    }

    fn send_notification(&mut self, method: &str, params: Value) -> io::Result<()> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        self.write_json(&payload)
    }

    fn send_request(&mut self, method: &str, params: Value) -> io::Result<i64> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        self.write_json(&payload)?;
        Ok(id)
    }

    fn send_response(&mut self, id: Value, result: Value) -> io::Result<()> {
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        });
        self.write_json(&payload)
    }

    fn write_json(&mut self, value: &Value) -> io::Result<()> {
        let body =
            serde_json::to_vec(value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write!(self.writer, "Content-Length: {}\r\n\r\n", body.len())?;
        self.writer.write_all(&body)?;
        self.writer.flush()
    }
}

struct AppState {
    zh: bool,
    use_canvas: bool,
    settings: PluginSettings,
    config: EffectiveConfig,
    badge_style: BadgeStyle,
    selected_template_idx: usize,
    workspace: Option<PathBuf>,
    remote_workspace: bool,
    open_pages: HashSet<String>,
    year: i32,
    month: u32,
    active_editor_path: Option<PathBuf>,
    active_date: Option<NaiveDate>,
    selected_date: Option<NaiveDate>,
    hovered_date: Option<NaiveDate>,
    pending_create: Option<PendingCreate>,
    day_files: HashMap<NaiveDate, Vec<PathBuf>>,
    watched_patterns: Vec<String>,
    #[cfg(test)]
    grid_scans: usize,
}

impl AppState {
    fn new(today: NaiveDate) -> Self {
        let settings = PluginSettings::default();
        let config = EffectiveConfig::resolve(&settings, None, true);
        Self {
            zh: true,
            use_canvas: false,
            badge_style: settings.badge_style,
            settings,
            config,
            selected_template_idx: 0,
            workspace: None,
            remote_workspace: false,
            open_pages: HashSet::new(),
            year: today.year(),
            month: today.month(),
            active_editor_path: None,
            active_date: None,
            selected_date: None,
            hovered_date: None,
            pending_create: None,
            day_files: HashMap::new(),
            watched_patterns: Vec::new(),
            #[cfg(test)]
            grid_scans: 0,
        }
    }

    fn date_selectable(&self, date: NaiveDate, today: NaiveDate) -> bool {
        self.config.allow_future_dates || date <= today
    }

    fn clamp_view_month(&mut self, today: NaiveDate) {
        if !self.config.allow_future_dates
            && (self.year, self.month) > (today.year(), today.month())
        {
            self.year = today.year();
            self.month = today.month();
        }
    }

    fn reload_config<W: Write>(
        &mut self,
        out: &mut HostOut<W>,
        today: NaiveDate,
        sync_badge: bool,
    ) -> io::Result<()> {
        self.resolve_config();
        if sync_badge {
            self.badge_style = self.config.badge_style;
        }
        self.clamp_view_month(today);
        self.refresh_grid_files();
        self.sync_active_date();
        self.update_file_watch(out)
    }

    fn resolve_config(&mut self) {
        let next = EffectiveConfig::resolve(&self.settings, self.workspace.as_deref(), self.zh);
        let selected = self.config.template_at(self.selected_template_idx);
        let index = next.templates.iter().position(|entry| entry == selected);

        // A right-click target may already include a numeric suffix. Validate the
        // inputs that produced it without allocating a different name on reload.
        if let Some(pending) = &self.pending_create
            && (index.is_none()
                || !next.confirm_before_create
                || next.daily_folder != self.config.daily_folder
                || next.date_format != self.config.date_format
                || next.templates_folder != self.config.templates_folder
                || next.template_date_format != self.config.template_date_format
                || next.template_time_format != self.config.template_time_format
                || self.workspace.as_deref().is_none_or(|ws| {
                    load_template(ws, &next, selected, self.zh) != pending.template
                }))
        {
            self.pending_create = None;
        }
        self.selected_template_idx = index.unwrap_or(0);
        self.config = next;
    }

    fn refresh_grid_files(&mut self) {
        let dates = grid_dates(self.year, self.month, self.config.week_starts_on);
        #[cfg(test)]
        {
            self.grid_scans += 1;
        }
        self.day_files = self.config.files_for_grid(
            &dates,
            self.workspace.as_deref(),
            self.selected_template_idx,
            self.zh,
        );
    }

    fn update_file_watch<W: Write>(&mut self, out: &mut HostOut<W>) -> io::Result<()> {
        if self.workspace.is_none() || self.remote_workspace {
            return Ok(());
        }
        let patterns = self.config.watch_patterns();
        if patterns != self.watched_patterns {
            self.watched_patterns = patterns.clone();
            out.send_request("winc/watchFiles", json!({ "patterns": patterns }))?;
        }
        Ok(())
    }

    fn sync_active_date(&mut self) {
        self.active_date = match (&self.workspace, &self.active_editor_path) {
            (Some(ws), Some(active)) => match_active_date(
                ws,
                active,
                &self.day_files,
                self.year,
                self.month,
                &self.config,
                self.zh,
            ),
            _ => None,
        };
    }

    fn render_all<W: Write>(&mut self, out: &mut HostOut<W>, today: NaiveDate) -> io::Result<()> {
        if self.open_pages.is_empty() {
            return Ok(());
        }
        self.refresh_grid_files();
        self.render_current_grid(out, today)
    }

    fn render_current_grid<W: Write>(
        &self,
        out: &mut HostOut<W>,
        today: NaiveDate,
    ) -> io::Result<()> {
        if self.open_pages.is_empty() {
            return Ok(());
        }
        let ctx = CalendarRenderContext {
            year: self.year,
            month: self.month,
            today,
            active_date: self.active_date,
            selected_date: self.selected_date,
            pending_create: self.pending_create.as_ref(),
            selected_template_idx: self.selected_template_idx,
            badge_style: self.badge_style,
            use_canvas: self.use_canvas,
            workspace: self.workspace.as_deref(),
            remote_workspace: self.remote_workspace,
            config: &self.config,
            day_files: &self.day_files,
            zh: self.zh,
        };
        let nodes = render_nodes(&ctx);
        for page in &self.open_pages {
            out.send_notification("winc/render", json!({ "page": page, "nodes": nodes }))?;
            if self.use_canvas && self.workspace.is_some() && !self.remote_workspace {
                out.send_notification(
                    "winc/redrawCanvas",
                    json!({ "page": page, "id": "calendar:canvas" }),
                )?;
            }
        }
        Ok(())
    }

    fn handle_message<W: Write>(
        &mut self,
        msg: &Value,
        out: &mut HostOut<W>,
        today: NaiveDate,
    ) -> io::Result<bool> {
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            return Ok(true);
        };
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

        match method {
            "winc/initialize" => {
                if let Some(locale) = params.get("locale").and_then(Value::as_str) {
                    self.zh = locale.to_ascii_lowercase().starts_with("zh");
                }
                self.use_canvas = cfg!(target_os = "macos")
                    && params
                        .get("capabilities")
                        .and_then(|c| c.get("canvas"))
                        .is_some_and(|v| v.is_object());
                if let Some(settings) = params.get("settings") {
                    self.settings = PluginSettings::from_json(settings);
                }
                self.pending_create = None;
                self.active_editor_path = None;
                self.watched_patterns.clear();
                self.workspace = None;
                self.remote_workspace = false;
                if let Some(ws) = params.get("workspace").and_then(Value::as_object) {
                    if ws.get("remote").is_some_and(|r| !r.is_null()) {
                        self.remote_workspace = true;
                    } else if let Some(path) = ws.get("path").and_then(Value::as_str) {
                        self.workspace = Some(PathBuf::from(path));
                    }
                }
                self.year = today.year();
                self.month = today.month();
                self.reload_config(out, today, true)?;
                self.render_current_grid(out, today)?;
            }
            "winc/settingsChanged" => {
                if let Some(settings) = params.get("settings") {
                    self.settings = PluginSettings::from_json(settings);
                }
                self.pending_create = None;
                self.reload_config(out, today, true)?;
                self.render_current_grid(out, today)?;
            }
            "winc/pageOpened" => {
                if let Some(page) = params.get("page").and_then(Value::as_str) {
                    self.open_pages.insert(page.to_string());
                    self.reload_config(out, today, false)?;
                    self.render_current_grid(out, today)?;
                }
            }
            "winc/pageClosed" => {
                if let Some(page) = params.get("page").and_then(Value::as_str) {
                    self.open_pages.remove(page);
                }
            }
            "winc/activeEditorChanged" => {
                self.active_editor_path = params
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|_| params.get("remote").is_none_or(Value::is_null))
                    .map(PathBuf::from);
                self.sync_active_date();
                self.render_current_grid(out, today)?;
            }
            "winc/filesChanged" | "winc/documentSaved" => {
                self.reload_config(out, today, false)?;
                self.render_current_grid(out, today)?;
            }
            "winc/change" => {
                if params.get("id").and_then(Value::as_str) == Some("template:select")
                    && params.get("property").and_then(Value::as_str) == Some("value")
                    && let Some(idx) = params.get("value").and_then(Value::as_u64)
                {
                    let idx = idx as usize;
                    if idx < self.config.templates.len() {
                        self.selected_template_idx = idx;
                        self.pending_create = None;
                        self.render_all(out, today)?;
                    }
                }
            }
            "winc/click" => {
                if let Some(id) = params.get("id").and_then(Value::as_str) {
                    self.handle_click(id, out, today)?;
                }
            }
            "winc/canvasFrame" => {
                if let Some(req_id) = msg.get("id").cloned() {
                    self.handle_canvas_frame(req_id, &params, out, today)?;
                }
            }
            "winc/exit" => {
                return Ok(false);
            }
            _ => {}
        }
        Ok(true)
    }

    fn handle_canvas_frame<W: Write>(
        &mut self,
        req_id: Value,
        params: &Value,
        out: &mut HostOut<W>,
        today: NaiveDate,
    ) -> io::Result<()> {
        let width_px = (params.get("width").and_then(Value::as_u64).unwrap_or(280) as u32)
            .clamp(1, MAX_CANVAS_DIMENSION);
        let height_px = (params.get("height").and_then(Value::as_u64).unwrap_or(244) as u32)
            .clamp(1, MAX_CANVAS_DIMENSION);
        let scale = params
            .get("scale")
            .and_then(Value::as_f64)
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(1.0);
        let logical_w = width_px as f64 / scale;
        let logical_h = height_px as f64 / scale;

        let mut page_needs_rerender = false;
        let mut grid_dirty = false;

        if let Some(events) = params.get("events").and_then(Value::as_array) {
            for ev in events {
                let kind = ev.get("type").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "move" => {
                        if let (Some(x), Some(y)) = (
                            ev.get("x").and_then(Value::as_f64),
                            ev.get("y").and_then(Value::as_f64),
                        ) {
                            let hit = hit_test_date(
                                logical_w,
                                logical_h,
                                x,
                                y,
                                self.year,
                                self.month,
                                self.config.week_starts_on,
                            )
                            .filter(|&d| self.date_selectable(d, today));
                            self.hovered_date = hit;
                        }
                    }
                    "cancel" => {
                        self.hovered_date = None;
                    }
                    "down" => {
                        let button = ev.get("button").and_then(Value::as_str).unwrap_or("");
                        if let (Some(x), Some(y)) = (
                            ev.get("x").and_then(Value::as_f64),
                            ev.get("y").and_then(Value::as_f64),
                        ) && let Some(date) = hit_test_date(
                            logical_w,
                            logical_h,
                            x,
                            y,
                            self.year,
                            self.month,
                            self.config.week_starts_on,
                        ) {
                            if !self.date_selectable(date, today) {
                                continue;
                            }
                            if (self.year, self.month) != (date.year(), date.month()) {
                                self.year = date.year();
                                self.month = date.month();
                                self.refresh_grid_files();
                            }
                            match button {
                                "left" => {
                                    if self.handle_left_click_date(date, out, today)? {
                                        grid_dirty = true;
                                    }
                                    page_needs_rerender = true;
                                }
                                "right" => {
                                    if self.handle_right_click_date(date, out, today)? {
                                        grid_dirty = true;
                                    }
                                    page_needs_rerender = true;
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Refresh disk state only when a click may have created or collided with a file.
        if grid_dirty {
            self.refresh_grid_files();
        }
        let draw_params = CanvasDrawParams {
            year: self.year,
            month: self.month,
            today,
            active_date: self.active_date,
            selected_date: self.selected_date,
            hovered_date: self.hovered_date,
            pending_create: self.pending_create.as_ref().map(|p| p.date),
            badge_style: self.badge_style,
            config: &self.config,
            day_files: &self.day_files,
            zh: self.zh,
        };
        let pixels = render_canvas_rgba(width_px, height_px, scale, &draw_params);

        let format = params
            .get("format")
            .and_then(Value::as_str)
            .unwrap_or("rgbaBase64");

        if format == "rgbaFile"
            && let Some(target) = params.get("target").and_then(Value::as_object)
            && let (Some(path), Some(token)) = (
                target.get("path").and_then(Value::as_str),
                target.get("token").and_then(Value::as_u64),
            )
        {
            fs::write(path, &pixels)?;
            out.send_response(
                req_id,
                json!({
                    "token": token,
                    "bytes": pixels.len(),
                    "width": width_px,
                    "height": height_px
                }),
            )?;
        } else {
            let data = encode_base64(&pixels);
            out.send_response(
                req_id,
                json!({
                    "data": data,
                    "width": width_px,
                    "height": height_px
                }),
            )?;
        }

        if page_needs_rerender {
            // Update surrounding page nodes (month heading, confirm card, multi-file list).
            let ctx = CalendarRenderContext {
                year: self.year,
                month: self.month,
                today,
                active_date: self.active_date,
                selected_date: self.selected_date,
                pending_create: self.pending_create.as_ref(),
                selected_template_idx: self.selected_template_idx,
                badge_style: self.badge_style,
                use_canvas: self.use_canvas,
                workspace: self.workspace.as_deref(),
                remote_workspace: self.remote_workspace,
                config: &self.config,
                day_files: &self.day_files,
                zh: self.zh,
            };
            let nodes = render_nodes(&ctx);
            for page in &self.open_pages {
                out.send_notification("winc/render", json!({ "page": page, "nodes": nodes }))?;
            }
        }

        Ok(())
    }

    fn handle_click<W: Write>(
        &mut self,
        id: &str,
        out: &mut HostOut<W>,
        today: NaiveDate,
    ) -> io::Result<()> {
        match id {
            "nav:prev" => {
                let (y, m) = shift_month(self.year, self.month, -1);
                self.year = y;
                self.month = m;
                self.pending_create = None;
                self.selected_date = None;
                self.hovered_date = None;
                self.refresh_grid_files();
                self.sync_active_date();
                self.render_current_grid(out, today)?;
            }
            "nav:next" => {
                if !self.config.allow_future_dates
                    && (self.year, self.month) >= (today.year(), today.month())
                {
                    return Ok(());
                }
                let (y, m) = shift_month(self.year, self.month, 1);
                self.year = y;
                self.month = m;
                self.pending_create = None;
                self.selected_date = None;
                self.hovered_date = None;
                self.refresh_grid_files();
                self.sync_active_date();
                self.render_current_grid(out, today)?;
            }
            "nav:badge" => {
                self.badge_style = match self.badge_style {
                    BadgeStyle::Dot => BadgeStyle::Count,
                    BadgeStyle::Count => BadgeStyle::Dot,
                };
                self.render_all(out, today)?;
            }
            "nav:refresh" => {
                self.pending_create = None;
                self.reload_config(out, today, false)?;
                self.render_current_grid(out, today)?;
            }
            "nav:today" => {
                if (self.year, self.month) != (today.year(), today.month()) {
                    self.year = today.year();
                    self.month = today.month();
                    self.refresh_grid_files();
                }
                if self.handle_left_click_date(today, out, today)? {
                    self.refresh_grid_files();
                }
                self.render_current_grid(out, today)?;
            }
            "confirm:cancel" => {
                self.pending_create = None;
                self.render_current_grid(out, today)?;
            }
            "confirm:create" => {
                if self.pending_create.is_some() {
                    // A settings file may have changed before the watch event arrives.
                    self.resolve_config();
                    self.clamp_view_month(today);
                    self.update_file_watch(out)?;
                    match self.pending_create.take() {
                        Some(pending) if self.date_selectable(pending.date, today) => {
                            self.create_and_open(
                                pending.date,
                                &pending.target_path,
                                pending.template,
                                out,
                            )?;
                        }
                        _ => {
                            let message = if self.zh {
                                "配置或模板已变更，已取消本次新建，请重新点击日期。"
                            } else {
                                "Configuration or template changed; creation cancelled. Please click the date again."
                            };
                            out.send_notification("winc/notify", json!({ "message": message }))?;
                        }
                    }
                    self.refresh_grid_files();
                    self.sync_active_date();
                    self.render_current_grid(out, today)?;
                }
            }
            _ => {
                if let Some(raw_date) = id.strip_prefix("day:")
                    && let Ok(date) = NaiveDate::parse_from_str(raw_date, "%Y-%m-%d")
                {
                    if !self.date_selectable(date, today) {
                        return Ok(());
                    }
                    if (self.year, self.month) != (date.year(), date.month()) {
                        self.year = date.year();
                        self.month = date.month();
                        self.refresh_grid_files();
                    }
                    if self.handle_left_click_date(date, out, today)? {
                        self.refresh_grid_files();
                    }
                    self.render_current_grid(out, today)?;
                } else if let Some(raw_idx) = id.strip_prefix("file:open:")
                    && let Ok(idx) = raw_idx.parse::<usize>()
                    && let Some(sel_date) = self.selected_date
                    && let Some(path) = self
                        .day_files
                        .get(&sel_date)
                        .and_then(|list| list.get(idx))
                        .cloned()
                {
                    self.active_date = Some(sel_date);
                    self.active_editor_path = Some(path.clone());
                    open_file_in_winc(out, &path)?;
                    self.render_current_grid(out, today)?;
                }
            }
        }
        Ok(())
    }

    /// Left-click on a selectable date:
    /// - If a file already exists for that date, open it (preferring the active template's target).
    /// - Otherwise, create from the active template and open (or prompt if confirmBeforeCreate is on).
    ///
    /// Returns `Ok(true)` if disk state may have changed and the grid should be rescanned.
    fn handle_left_click_date<W: Write>(
        &mut self,
        date: NaiveDate,
        out: &mut HostOut<W>,
        today: NaiveDate,
    ) -> io::Result<bool> {
        if !self.date_selectable(date, today) {
            return Ok(false);
        }
        let Some(ws) = self.workspace.clone() else {
            return Ok(false);
        };
        let active_tpl = self.config.template_at(self.selected_template_idx);
        let target = match self.config.target_path(&ws, active_tpl, date, self.zh) {
            Ok(p) => p,
            Err(err) => {
                let message = if self.zh {
                    format!("无效的文件路径配置：{err}")
                } else {
                    format!("Invalid file path configuration: {err}")
                };
                out.send_notification("winc/notify", json!({ "message": message }))?;
                return Ok(false);
            }
        };

        self.selected_date = Some(date);

        // 1. Existing file for this date -> open immediately.
        let existing_to_open = if target.is_file() {
            Some(target.clone())
        } else {
            self.day_files
                .get(&date)
                .and_then(|list| list.first())
                .cloned()
        };
        if let Some(path) = existing_to_open {
            self.pending_create = None;
            self.active_date = Some(date);
            self.active_editor_path = Some(path.clone());
            open_file_in_winc(out, &path)?;
            return Ok(false);
        }

        // 2. Missing -> create (or ask confirmation if enabled).
        self.begin_create(
            date,
            target,
            load_template(&ws, &self.config, active_tpl, self.zh),
            out,
        )
    }

    /// Right-click on a selectable date:
    /// Always create a new file for that date using the currently selected template
    /// (allocating a non-colliding `-2`, `-3`, ... sibling if the default name already exists).
    /// Returns `Ok(true)` if disk state may have changed and the grid should be rescanned.
    fn handle_right_click_date<W: Write>(
        &mut self,
        date: NaiveDate,
        out: &mut HostOut<W>,
        today: NaiveDate,
    ) -> io::Result<bool> {
        if !self.date_selectable(date, today) {
            return Ok(false);
        }
        let Some(ws) = self.workspace.clone() else {
            return Ok(false);
        };
        let active_tpl = self.config.template_at(self.selected_template_idx);
        let target = match self
            .config
            .allocate_new_target_path(&ws, active_tpl, date, self.zh)
        {
            Ok(p) => p,
            Err(err) => {
                let message = if self.zh {
                    format!("无法生成新文件路径：{err}")
                } else {
                    format!("Could not allocate new file path: {err}")
                };
                out.send_notification("winc/notify", json!({ "message": message }))?;
                return Ok(false);
            }
        };

        self.selected_date = Some(date);

        self.begin_create(
            date,
            target,
            load_template(&ws, &self.config, active_tpl, self.zh),
            out,
        )
    }

    fn begin_create<W: Write>(
        &mut self,
        date: NaiveDate,
        target: PathBuf,
        template: (String, Option<String>),
        out: &mut HostOut<W>,
    ) -> io::Result<bool> {
        if self.config.confirm_before_create {
            self.pending_create = Some(PendingCreate {
                date,
                target_path: target,
                template,
            });
            return Ok(false);
        }
        self.create_and_open(date, &target, template, out)
    }

    fn create_and_open<W: Write>(
        &mut self,
        date: NaiveDate,
        target: &Path,
        (template_text, warning): (String, Option<String>),
        out: &mut HostOut<W>,
    ) -> io::Result<bool> {
        if let Some(warn_msg) = warning {
            out.send_notification("winc/notify", json!({ "message": warn_msg }))?;
        }

        let title = target
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let filename = target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let ext = target
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let now_time = Local::now().time();
        let content = render_template(
            &template_text,
            &TemplateVars {
                date,
                time: now_time,
                title: &title,
                filename: &filename,
                ext: &ext,
                default_date_fmt: &self.config.template_date_format,
                default_time_fmt: &self.config.template_time_format,
                zh: self.zh,
            },
        );

        match create_note(target, &content) {
            Ok(()) => {
                self.active_date = Some(date);
                self.active_editor_path = Some(target.to_path_buf());
                open_file_in_winc(out, target)?;
                Ok(true)
            }
            Err(err) => {
                let already_exists = err.kind() == io::ErrorKind::AlreadyExists;
                let message = if self.zh {
                    format!("创建文件失败：{} ({})", target.display(), err)
                } else {
                    format!("Failed to create file: {} ({})", target.display(), err)
                };
                out.send_notification("winc/notify", json!({ "message": message }))?;
                Ok(already_exists)
            }
        }
    }
}

fn load_template(
    ws: &Path,
    config: &EffectiveConfig,
    entry: &TemplateEntry,
    zh: bool,
) -> (String, Option<String>) {
    match &entry.source {
        TemplateSource::File(raw) => match config.resolve_template_file_path(ws, raw) {
            Ok(path) => match fs::read_to_string(&path) {
                Ok(text) => (text, None),
                Err(_) => {
                    let warn = if zh {
                        format!("未找到模板文件 {raw}，已改用内置模板。")
                    } else {
                        format!("Template file not found ({raw}); using built-in template.")
                    };
                    (default_template(zh).to_string(), Some(warn))
                }
            },
            Err(err) => {
                let warn = if zh {
                    format!("模板路径无效（{err}），已改用内置模板。")
                } else {
                    format!("Invalid template path ({err}); using built-in template.")
                };
                (default_template(zh).to_string(), Some(warn))
            }
        },
        TemplateSource::Inline(text) => (text.clone(), None),
        TemplateSource::BuiltIn => (default_template(zh).to_string(), None),
    }
}

fn create_note(target: &Path, content: &str) -> io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    file.write_all(content.as_bytes())?;
    file.flush()
}

fn open_file_in_winc<W: Write>(out: &mut HostOut<W>, path: &Path) -> io::Result<()> {
    out.send_notification(
        "winc/openFile",
        json!({
            "path": path.to_string_lossy(),
            "view": "text"
        }),
    )
}

fn match_active_date(
    workspace: &Path,
    active_path: &Path,
    day_files: &HashMap<NaiveDate, Vec<PathBuf>>,
    view_year: i32,
    view_month: u32,
    config: &EffectiveConfig,
    zh: bool,
) -> Option<NaiveDate> {
    let canonical_active = fs::canonicalize(active_path).ok();
    for (&date, files) in day_files {
        if files
            .iter()
            .any(|p| paths_match_cached(p, active_path, canonical_active.as_deref()))
        {
            return Some(date);
        }
    }

    let primary = config.primary_template();
    let primary_folder = primary.folder.as_deref().unwrap_or(&config.daily_folder);
    let primary_root = if primary_folder.is_empty() {
        workspace.to_path_buf()
    } else {
        workspace.join(primary_folder)
    };
    let canonical_root = fs::canonicalize(&primary_root).ok();
    let in_primary_root = active_path.starts_with(&primary_root)
        || match (canonical_active.as_deref(), canonical_root.as_deref()) {
            (Some(ca), Some(cr)) => ca.starts_with(cr),
            _ => false,
        };
    if !in_primary_root {
        return None;
    }

    let active_rel_from_root = active_path.strip_prefix(&primary_root).ok().or_else(|| {
        match (canonical_active.as_deref(), canonical_root.as_deref()) {
            (Some(ca), Some(cr)) => ca.strip_prefix(cr).ok(),
            _ => None,
        }
    });

    let anchor = NaiveDate::from_ymd_opt(view_year, view_month, 15)?;
    for delta in -400..=400 {
        let date = anchor + Duration::days(delta);
        if let Ok(candidate) = config.target_path(workspace, primary, date, zh) {
            if candidate == active_path {
                return Some(date);
            }
            if let Some(active_rel) = active_rel_from_root
                && candidate.strip_prefix(&primary_root).ok() == Some(active_rel)
            {
                return Some(date);
            }
        }
    }
    None
}

fn paths_match_cached(candidate: &Path, active: &Path, canonical_active: Option<&Path>) -> bool {
    if candidate == active {
        return true;
    }
    let Some(ca) = canonical_active else {
        return false;
    };
    fs::canonicalize(candidate).is_ok_and(|cc| cc == ca)
}

fn read_message<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if content_length.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, val)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
            && let Ok(len) = val.trim().parse::<usize>()
        {
            content_length = Some(len);
        }
    }

    let Some(len) = content_length else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let msg: Value =
        serde_json::from_slice(&buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(msg))
}

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut out = HostOut::new(stdout.lock());

    let mut state = AppState::new(Local::now().date_naive());

    while let Ok(Some(msg)) = read_message(&mut reader) {
        let today = Local::now().date_naive();
        match state.handle_message(&msg, &mut out, today) {
            Ok(true) => {}
            Ok(false) | Err(_) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn parse_framed_messages(bytes: &[u8]) -> Vec<Value> {
        let mut reader = BufReader::new(bytes);
        let mut msgs = Vec::new();
        while let Ok(Some(m)) = read_message(&mut reader) {
            msgs.push(m);
        }
        msgs
    }

    fn make_temp_vault(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("winc-cal-e2e-{name}-{nonce}"));
        fs::create_dir_all(dir.join(".obsidian")).unwrap();
        fs::create_dir_all(dir.join("90-templates")).unwrap();
        fs::write(
            dir.join(".obsidian/daily-notes.json"),
            r#"{"format":"YYYY/MM/DD","folder":"01-daily","template":"90-templates/每日草稿模板.md"}"#,
        )
        .unwrap();
        fs::write(
            dir.join(".obsidian/templates.json"),
            r#"{"folder":"90-templates","dateFormat":"YYYY-MM-DD","timeFormat":"HH:mm"}"#,
        )
        .unwrap();
        fs::write(
            dir.join("90-templates/每日草稿模板.md"),
            "---\ndate: {{date:YYYY-MM-DD}}\ntype: daily-draft\n---\n\n# {{date:YYYY-MM-DD}} 草稿\n",
        )
        .unwrap();
        fs::write(
            dir.join("90-templates/query.sql"),
            "-- File: {{filename}}\n-- Date: {{date:YYYY-MM-DD}}\nSELECT 1;\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn future_dates_are_blocked_by_default() {
        let vault = make_temp_vault("future-blocked");
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let mut buf = Vec::new();
        let mut out = HostOut::new(&mut buf);
        let mut state = AppState::new(today);

        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/initialize",
                    "params": {
                        "locale": "zh-CN",
                        "settings": { "confirmBeforeCreate": false },
                        "workspace": { "path": vault.to_string_lossy(), "remote": null }
                    }
                }),
                &mut out,
                today,
            )
            .unwrap();
        // Attempt clicking future date 2026-12-29
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/click",
                    "params": { "page": "calendar", "id": "day:2026-12-29" }
                }),
                &mut out,
                today,
            )
            .unwrap();
        // Attempt clicking next month
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/click",
                    "params": { "page": "calendar", "id": "nav:next" }
                }),
                &mut out,
                today,
            )
            .unwrap();

        assert!(!vault.join("01-daily/2026/12/29.md").exists());
        assert_eq!((state.year, state.month), (2026, 12));
        fs::remove_dir_all(&vault).unwrap();
    }

    #[test]
    fn canvas_left_click_opens_existing_and_right_click_creates_new_from_template() {
        let vault = make_temp_vault("canvas-lr");
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let mut buf = Vec::new();
        let mut out = HostOut::new(&mut buf);
        let mut state = AppState::new(today);

        // Initialize with canvas capability and confirmBeforeCreate=false
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/initialize",
                    "params": {
                        "locale": "zh-CN",
                        "settings": { "badgeStyle": "count", "confirmBeforeCreate": false },
                        "workspace": { "path": vault.to_string_lossy(), "remote": null },
                        "capabilities": { "canvas": { "version": 1 } }
                    }
                }),
                &mut out,
                today,
            )
            .unwrap();
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/pageOpened",
                    "params": { "page": "calendar" }
                }),
                &mut out,
                today,
            )
            .unwrap();

        // 2026-12-01 is at row=0, col=1 (center ~ x=62, y=45 in 280x244 logical canvas)
        let target_file = vault.join("target-frame.rgba");
        // 1. Left-click 2026-12-01 (missing) -> creates 01-daily/2026/12/01.md
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 10,
                    "method": "winc/canvasFrame",
                    "params": {
                        "page": "calendar",
                        "tab": 1,
                        "id": "calendar:canvas",
                        "width": 560,
                        "height": 488,
                        "scale": 2.0,
                        "initial": true,
                        "format": "rgbaFile",
                        "target": { "path": target_file.to_string_lossy(), "token": 101 },
                        "events": [
                            { "type": "down", "button": "left", "clicks": 1, "x": 62.0, "y": 45.0, "buttons": ["left"], "modifiers": [] }
                        ]
                    }
                }),
                &mut out,
                today,
            )
            .unwrap();
        assert!(vault.join("01-daily/2026/12/01.md").is_file());

        // 2. Right-click same date 2026-12-01 with same template -> creates non-colliding 01-2.md
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 11,
                    "method": "winc/canvasFrame",
                    "params": {
                        "page": "calendar",
                        "tab": 1,
                        "id": "calendar:canvas",
                        "width": 560,
                        "height": 488,
                        "scale": 2.0,
                        "initial": false,
                        "format": "rgbaFile",
                        "target": { "path": target_file.to_string_lossy(), "token": 102 },
                        "events": [
                            { "type": "down", "button": "right", "clicks": 1, "x": 62.0, "y": 45.0, "buttons": ["right"], "modifiers": [] }
                        ]
                    }
                }),
                &mut out,
                today,
            )
            .unwrap();
        assert!(vault.join("01-daily/2026/12/01-2.md").is_file());

        // 3. Switch template to query.sql (index 1) and right-click 2026-12-01 -> creates 01.sql
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/change",
                    "params": { "page": "calendar", "id": "template:select", "property": "value", "value": 1 }
                }),
                &mut out,
                today,
            )
            .unwrap();
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 12,
                    "method": "winc/canvasFrame",
                    "params": {
                        "page": "calendar",
                        "tab": 1,
                        "id": "calendar:canvas",
                        "width": 560,
                        "height": 488,
                        "scale": 2.0,
                        "initial": false,
                        "format": "rgbaFile",
                        "target": { "path": target_file.to_string_lossy(), "token": 103 },
                        "events": [
                            { "type": "down", "button": "right", "clicks": 1, "x": 62.0, "y": 45.0, "buttons": ["right"], "modifiers": [] }
                        ]
                    }
                }),
                &mut out,
                today,
            )
            .unwrap();
        assert!(vault.join("01-daily/2026/12/01.sql").is_file());
        assert_eq!(
            state
                .day_files
                .get(&NaiveDate::from_ymd_opt(2026, 12, 1).unwrap())
                .map(Vec::len),
            Some(3)
        );

        drop(out);
        let msgs = parse_framed_messages(&buf);
        let open_paths: Vec<&str> = msgs
            .iter()
            .filter(|m| m["method"] == "winc/openFile")
            .filter_map(|m| m["params"]["path"].as_str())
            .collect();
        assert_eq!(open_paths.len(), 3);
        assert!(open_paths[0].ends_with("01.md"));
        assert!(open_paths[1].ends_with("01-2.md"));
        assert!(open_paths[2].ends_with("01.sql"));

        fs::remove_dir_all(&vault).unwrap();
    }

    #[test]
    fn confirm_before_create_waits_for_confirmation_click() {
        let vault = make_temp_vault("confirm");
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let mut buf = Vec::new();
        let mut out = HostOut::new(&mut buf);
        let mut state = AppState::new(today);

        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/initialize",
                    "params": {
                        "locale": "zh-CN",
                        "settings": {},
                        "workspace": { "path": vault.to_string_lossy(), "remote": null }
                    }
                }),
                &mut out,
                today,
            )
            .unwrap();
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/pageOpened",
                    "params": { "page": "calendar" }
                }),
                &mut out,
                today,
            )
            .unwrap();
        // Click selectable past date 2026-12-27 (not future!)
        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/click",
                    "params": { "page": "calendar", "id": "day:2026-12-27" }
                }),
                &mut out,
                today,
            )
            .unwrap();

        let target = vault.join("01-daily/2026/12/27.md");
        assert!(!target.exists());
        assert_eq!(
            state.pending_create.as_ref().map(|p| p.date),
            NaiveDate::from_ymd_opt(2026, 12, 27)
        );

        state
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "method": "winc/click",
                    "params": { "page": "calendar", "id": "confirm:create" }
                }),
                &mut out,
                today,
            )
            .unwrap();

        assert!(target.is_file());
        assert_eq!(state.pending_create, None);
        fs::remove_dir_all(&vault).unwrap();
    }
    fn local_state(vault: &Path) -> (AppState, NaiveDate, HostOut<Vec<u8>>) {
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let mut state = AppState::new(today);
        let mut out = HostOut::new(Vec::new());
        state.workspace = Some(vault.to_owned());
        state.open_pages.insert("calendar".into());
        state.reload_config(&mut out, today, true).unwrap();
        (state, today, out)
    }

    #[test]
    fn concurrent_creator_keeps_file_and_is_not_opened() {
        let vault = make_temp_vault("race");
        let (mut state, today, mut out) = local_state(&vault);
        state
            .handle_right_click_date(today, &mut out, today)
            .unwrap();
        let target = state.pending_create.as_ref().unwrap().target_path.clone();
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "other writer").unwrap();
        state
            .handle_click("confirm:create", &mut out, today)
            .unwrap();
        let messages = parse_framed_messages(out.writer.get_ref());
        let content = fs::read_to_string(target).unwrap();
        fs::remove_dir_all(vault).unwrap();
        assert_eq!(content, "other writer");
        assert!(!messages.iter().any(|m| m["method"] == "winc/openFile"));
        assert!(messages.iter().any(|m| m["method"] == "winc/notify"));
        assert!(state.pending_create.is_none() && state.active_editor_path.is_none());
    }

    #[test]
    fn duplicate_names_follow_selected_entry_after_reordering() {
        let vault = make_temp_vault("duplicate");
        let file = vault.join(".winc-calendar.json");
        let a = json!({"name":"note","content":"A"});
        let b = json!({"name":"note","content":"B"});
        fs::write(&file, json!([a, b]).to_string()).unwrap();
        let (mut state, today, mut out) = local_state(&vault);
        state.selected_template_idx = 2;
        let selected = state.config.templates[2].clone();
        fs::write(file, json!([{"name":"extra"},a,b]).to_string()).unwrap();
        state.reload_config(&mut out, today, false).unwrap();
        fs::remove_dir_all(vault).unwrap();
        assert_eq!(
            state.config.templates[state.selected_template_idx],
            selected
        );
    }

    #[test]
    fn stale_confirmation_cannot_use_changed_folder_or_template() {
        for (path, replacement) in [
            (".obsidian/daily-notes.json", r#"{"folder":"new"}"#),
            ("90-templates/每日草稿模板.md", "changed"),
            (".obsidian/templates.json", r#"{"dateFormat":"DD"}"#),
        ] {
            let vault = make_temp_vault("stale");
            let (mut state, today, mut out) = local_state(&vault);
            state
                .handle_left_click_date(today, &mut out, today)
                .unwrap();
            let target = state.pending_create.as_ref().unwrap().target_path.clone();
            fs::write(vault.join(path), replacement).unwrap();
            state
                .handle_message(&json!({"method":"winc/filesChanged"}), &mut out, today)
                .unwrap();
            state
                .handle_click("confirm:create", &mut out, today)
                .unwrap();
            let created = target.exists() || vault.join("new").exists();
            fs::remove_dir_all(vault).unwrap();
            assert!(!created && state.active_editor_path.is_none(), "{path}");
            assert!(state.pending_create.is_none());
        }
    }

    #[test]
    fn confirmation_checks_template_before_watch_event() {
        let vault = make_temp_vault("late-watch");
        let (mut state, today, mut out) = local_state(&vault);
        state
            .handle_right_click_date(today, &mut out, today)
            .unwrap();
        fs::write(vault.join("90-templates/每日草稿模板.md"), "changed").unwrap();
        state
            .handle_click("confirm:create", &mut out, today)
            .unwrap();
        let created = vault.join("01-daily").exists();
        fs::remove_dir_all(vault).unwrap();
        assert!(!created && state.pending_create.is_none());
        assert!(state.active_editor_path.is_none());
    }

    #[test]
    fn unrelated_save_preserves_confirmed_sibling_and_grid_order() {
        let vault = make_temp_vault("sibling");
        let folder = vault.join("01-daily/2026/12");
        fs::create_dir_all(&folder).unwrap();
        let primary = folder.join("28.md");
        let sibling = folder.join("28-2.md");
        let extra = folder.join("28.sql");
        fs::write(&primary, "existing").unwrap();
        let (mut state, today, mut out) = local_state(&vault);
        state
            .handle_right_click_date(today, &mut out, today)
            .unwrap();
        fs::write(&extra, "other").unwrap();
        state
            .handle_message(&json!({"method":"winc/documentSaved"}), &mut out, today)
            .unwrap();
        assert_eq!(state.day_files[&today], [primary.clone(), extra.clone()]);
        state
            .handle_click("confirm:create", &mut out, today)
            .unwrap();
        assert_eq!(state.active_editor_path.as_ref(), Some(&sibling));
        assert!(
            fs::read_to_string(&sibling)
                .unwrap()
                .contains("daily-draft")
        );
        assert_eq!(fs::read_to_string(&primary).unwrap(), "existing");
        assert_eq!(state.day_files[&today], [primary, sibling, extra]);
        fs::remove_dir_all(vault).unwrap();
    }

    #[test]
    fn remote_path_never_enables_local_access() {
        let vault = make_temp_vault("remote");
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let mut state = AppState::new(today);
        let mut out = HostOut::new(Vec::new());
        state
            .handle_message(
                &json!({"method":"winc/initialize","params":{
                    "workspace":{"remote":{"host":"example"},"path":vault},
                    "settings":{"confirmBeforeCreate":false}
                }}),
                &mut out,
                today,
            )
            .unwrap();
        state.handle_click("nav:today", &mut out, today).unwrap();
        let created = vault.join("01-daily").exists();
        fs::remove_dir_all(vault).unwrap();
        assert!(!created && state.remote_workspace && state.workspace.is_none());
        assert!(!state.config.from_obsidian && state.day_files.is_empty());
        assert!(parse_framed_messages(out.writer.get_ref()).is_empty());
    }

    #[test]
    fn reload_and_render_scan_once_per_event() {
        let vault = make_temp_vault("scan");
        let (mut state, today, mut out) = local_state(&vault);
        let mut counts = Vec::new();
        for method in [
            "winc/pageOpened",
            "winc/filesChanged",
            "winc/documentSaved",
            "winc/settingsChanged",
        ] {
            state.grid_scans = 0;
            state
                .handle_message(
                    &json!({"method":method,"params":{"page":"calendar"}}),
                    &mut out,
                    today,
                )
                .unwrap();
            counts.push(state.grid_scans);
        }
        fs::remove_dir_all(vault).unwrap();
        assert_eq!(counts, [1, 1, 1, 1]);
    }

    #[test]
    fn canvas_hover_skips_rescan_and_click_only_rescans_when_mutating() {
        let vault = make_temp_vault("hover-scan");
        let existing = vault.join("01-daily/2026/12/01.md");
        fs::create_dir_all(existing.parent().unwrap()).unwrap();
        fs::write(&existing, "existing").unwrap();
        let (mut state, today, mut out) = local_state(&vault);
        state.settings.confirm_before_create = false;
        state.reload_config(&mut out, today, false).unwrap();

        // Hover move & cancel must not rescan disk.
        state.grid_scans = 0;
        state
            .handle_message(
                &json!({
                    "id": 21,
                    "method": "winc/canvasFrame",
                    "params": {
                        "width": 560,
                        "height": 488,
                        "scale": 2.0,
                        "events": [
                            { "type": "move", "x": 62.0, "y": 45.0 },
                            { "type": "cancel" }
                        ]
                    }
                }),
                &mut out,
                today,
            )
            .unwrap();
        assert_eq!(state.grid_scans, 0);

        // Left-click existing file in current month must not rescan disk.
        state.grid_scans = 0;
        state
            .handle_message(
                &json!({
                    "id": 22,
                    "method": "winc/canvasFrame",
                    "params": {
                        "width": 560,
                        "height": 488,
                        "scale": 2.0,
                        "events": [
                            { "type": "down", "button": "left", "x": 62.0, "y": 45.0 }
                        ]
                    }
                }),
                &mut out,
                today,
            )
            .unwrap();
        assert_eq!(state.grid_scans, 0);
        assert_eq!(state.active_editor_path.as_ref(), Some(&existing));

        // Right-click creates a new sibling file -> exactly 1 rescan.
        state.grid_scans = 0;
        state
            .handle_message(
                &json!({
                    "id": 23,
                    "method": "winc/canvasFrame",
                    "params": {
                        "width": 560,
                        "height": 488,
                        "scale": 2.0,
                        "events": [
                            { "type": "down", "button": "right", "x": 62.0, "y": 45.0 }
                        ]
                    }
                }),
                &mut out,
                today,
            )
            .unwrap();
        assert_eq!(state.grid_scans, 1);
        assert!(vault.join("01-daily/2026/12/01-2.md").is_file());
        fs::remove_dir_all(vault).unwrap();
    }

    #[test]
    fn active_editor_changed_avoids_rescan_and_matches_daily_files_only() {
        let vault = make_temp_vault("active-editor");
        let outside = vault.join("notes/random.md");
        let past_daily = vault.join("01-daily/2026/08/15.md");
        fs::create_dir_all(outside.parent().unwrap()).unwrap();
        fs::create_dir_all(past_daily.parent().unwrap()).unwrap();
        fs::write(&outside, "outside").unwrap();
        fs::write(&past_daily, "past").unwrap();

        let (mut state, today, mut out) = local_state(&vault);
        state.grid_scans = 0;
        state
            .handle_message(
                &json!({
                    "method": "winc/activeEditorChanged",
                    "params": { "path": outside.to_string_lossy(), "remote": null }
                }),
                &mut out,
                today,
            )
            .unwrap();
        assert_eq!(state.grid_scans, 0);
        assert_eq!(state.active_date, None);

        state
            .handle_message(
                &json!({
                    "method": "winc/activeEditorChanged",
                    "params": { "path": past_daily.to_string_lossy(), "remote": null }
                }),
                &mut out,
                today,
            )
            .unwrap();
        assert_eq!(state.grid_scans, 0);
        assert_eq!(state.active_date, NaiveDate::from_ymd_opt(2026, 8, 15));
        fs::remove_dir_all(vault).unwrap();
    }

    #[test]
    fn stale_confirmation_notifies_user_when_cancelled() {
        let vault = make_temp_vault("stale-notify");
        let (mut state, today, mut out) = local_state(&vault);
        state
            .handle_left_click_date(today, &mut out, today)
            .unwrap();
        fs::write(vault.join("90-templates/每日草稿模板.md"), "changed").unwrap();
        state
            .handle_click("confirm:create", &mut out, today)
            .unwrap();
        let messages = parse_framed_messages(out.writer.get_ref());
        assert!(messages.iter().any(|m| m["method"] == "winc/notify"));
        assert!(!vault.join("01-daily").exists());
        assert!(state.pending_create.is_none());
        fs::remove_dir_all(vault).unwrap();
    }

    #[test]
    fn nav_today_and_day_click_do_not_double_scan_without_creation() {
        let vault = make_temp_vault("nav-today-scan");
        let (mut state, today, mut out) = local_state(&vault);
        // Same month, confirm_before_create=true -> opens confirm card with 0 extra scans.
        state.grid_scans = 0;
        state.handle_click("nav:today", &mut out, today).unwrap();
        assert_eq!(state.grid_scans, 0);
        assert!(state.pending_create.is_some());

        // Cancelling confirmation also needs 0 disk scans.
        state.grid_scans = 0;
        state
            .handle_click("confirm:cancel", &mut out, today)
            .unwrap();
        assert_eq!(state.grid_scans, 0);

        // Creating directly (confirm_before_create=false) scans once to pick up the new file.
        state.settings.confirm_before_create = false;
        state.reload_config(&mut out, today, false).unwrap();
        state.grid_scans = 0;
        state.handle_click("nav:today", &mut out, today).unwrap();
        assert_eq!(state.grid_scans, 1);
        assert!(vault.join("01-daily/2026/12/28.md").is_file());
        fs::remove_dir_all(vault).unwrap();
    }
}
