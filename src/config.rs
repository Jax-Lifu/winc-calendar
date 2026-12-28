use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::Value;

use crate::template::format_path_date;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeekStart {
    Monday,
    Sunday,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeStyle {
    Dot,
    Count,
}

const DEFAULT_DAILY_FOLDER: &str = "calendar";
const DEFAULT_DATE_FORMAT: &str = "YYYY-MM-DD";

#[derive(Debug, Clone)]
pub struct PluginSettings {
    pub badge_style: BadgeStyle,
    pub daily_folder: String,
    pub date_format: String,
    pub custom_date_format: String,
    pub template_file: String,
    pub templates_folder: String,
    pub default_template_content: String,
    pub custom_templates: String,
    pub week_starts_on: WeekStart,
    pub allow_future_dates: bool,
    pub confirm_before_create: bool,
    pub use_obsidian_config: bool,
}

impl Default for PluginSettings {
    fn default() -> Self {
        Self {
            badge_style: BadgeStyle::Dot,
            daily_folder: DEFAULT_DAILY_FOLDER.to_string(),
            date_format: DEFAULT_DATE_FORMAT.to_string(),
            custom_date_format: String::new(),
            template_file: String::new(),
            templates_folder: String::new(),
            default_template_content: String::new(),
            custom_templates: String::new(),
            week_starts_on: WeekStart::Monday,
            allow_future_dates: false,
            confirm_before_create: true,
            use_obsidian_config: true,
        }
    }
}

impl PluginSettings {
    pub fn from_json(value: &Value) -> Self {
        let mut out = Self::default();
        let Some(obj) = value.as_object() else {
            return out;
        };
        if let Some(s) = obj.get("badgeStyle").and_then(Value::as_str) {
            out.badge_style = match s {
                "count" => BadgeStyle::Count,
                _ => BadgeStyle::Dot,
            };
        }
        if let Some(s) = obj.get("dailyFolder").and_then(Value::as_str) {
            out.daily_folder = s.trim().to_string();
        }
        if let Some(s) = obj.get("dateFormat").and_then(Value::as_str) {
            out.date_format = s.trim().to_string();
        }
        if let Some(s) = obj.get("customDateFormat").and_then(Value::as_str) {
            out.custom_date_format = s.trim().to_string();
        }
        if let Some(s) = obj.get("templateFile").and_then(Value::as_str) {
            out.template_file = s.trim().to_string();
        }
        if let Some(s) = obj.get("templatesFolder").and_then(Value::as_str) {
            out.templates_folder = s.trim().to_string();
        }
        if let Some(s) = obj.get("defaultTemplateContent").and_then(Value::as_str) {
            out.default_template_content = s.to_string();
        }
        if let Some(s) = obj.get("customTemplates").and_then(Value::as_str) {
            out.custom_templates = s.to_string();
        }
        if let Some(s) = obj.get("weekStartsOn").and_then(Value::as_str) {
            out.week_starts_on = match s {
                "sunday" => WeekStart::Sunday,
                _ => WeekStart::Monday,
            };
        }
        if let Some(b) = obj.get("allowFutureDates").and_then(Value::as_bool) {
            out.allow_future_dates = b;
        }
        if let Some(b) = obj.get("confirmBeforeCreate").and_then(Value::as_bool) {
            out.confirm_before_create = b;
        }
        if let Some(b) = obj.get("useObsidianConfig").and_then(Value::as_bool) {
            out.use_obsidian_config = b;
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateSource {
    File(String),
    Inline(String),
    BuiltIn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateEntry {
    pub name: String,
    pub folder: Option<String>,
    pub format: Option<String>,
    pub source: TemplateSource,
    /// When true and this template has no explicit format, append `-{name}` to avoid
    /// colliding with the primary template when both produce the same extension.
    pub auto_suffix: bool,
}

impl TemplateEntry {
    pub fn display_label(&self, default_ext: &str) -> String {
        let ext = self.effective_extension(default_ext);
        if ext.is_empty() {
            self.name.clone()
        } else {
            format!("{} (.{})", self.name, ext)
        }
    }

    pub fn effective_extension(&self, fallback_ext: &str) -> String {
        if let Some(fmt) = self.format.as_deref()
            && let Some(ext) = extract_explicit_extension(fmt)
        {
            return ext;
        }
        if let TemplateSource::File(path) = &self.source
            && let Some(ext) = extract_explicit_extension(path)
        {
            return ext;
        }
        fallback_ext.to_string()
    }
}

#[derive(Debug, Deserialize, Default)]
struct ObsidianDailyNotesConfig {
    folder: Option<String>,
    format: Option<String>,
    template: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ObsidianTemplatesConfig {
    folder: Option<String>,
    date_format: Option<String>,
    time_format: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct CustomTemplateSpec {
    name: String,
    folder: Option<String>,
    format: Option<String>,
    template: Option<String>,
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum WorkspaceCalendarFile {
    List(Vec<CustomTemplateSpec>),
    Object { templates: Vec<CustomTemplateSpec> },
}

#[derive(Debug, Clone)]
pub struct EffectiveConfig {
    pub badge_style: BadgeStyle,
    pub daily_folder: String,
    pub date_format: String,
    pub templates_folder: Option<String>,
    pub template_date_format: String,
    pub template_time_format: String,
    pub templates: Vec<TemplateEntry>,
    pub week_starts_on: WeekStart,
    pub allow_future_dates: bool,
    pub confirm_before_create: bool,
    pub from_obsidian: bool,
}

impl EffectiveConfig {
    pub fn resolve(settings: &PluginSettings, workspace: Option<&Path>, zh: bool) -> Self {
        let mut obs_daily: Option<ObsidianDailyNotesConfig> = None;
        let mut obs_templates: Option<ObsidianTemplatesConfig> = None;

        if settings.use_obsidian_config
            && let Some(ws) = workspace
        {
            let daily_cfg_path = ws.join(".obsidian").join("daily-notes.json");
            if let Ok(raw) = fs::read_to_string(&daily_cfg_path) {
                obs_daily = serde_json::from_str(&raw).ok();
            }
            let tpl_cfg_path = ws.join(".obsidian").join("templates.json");
            if let Ok(raw) = fs::read_to_string(&tpl_cfg_path) {
                obs_templates = serde_json::from_str(&raw).ok();
            }
        }

        let mut from_obsidian = false;

        let normalized_setting_folder = normalize_folder_setting(&settings.daily_folder);
        let folder_is_custom =
            !settings.daily_folder.is_empty() && normalized_setting_folder != DEFAULT_DAILY_FOLDER;
        let daily_folder = if folder_is_custom {
            normalized_setting_folder
        } else if let Some(folder) = obs_daily.as_ref().and_then(|c| c.folder.as_deref()) {
            from_obsidian = true;
            normalize_folder_setting(folder)
        } else {
            DEFAULT_DAILY_FOLDER.to_string()
        };

        let explicit_format = if settings.date_format == "custom" {
            let custom = settings.custom_date_format.trim();
            (!custom.is_empty()).then(|| custom.to_string())
        } else if !settings.date_format.is_empty() && settings.date_format != DEFAULT_DATE_FORMAT {
            Some(settings.date_format.clone())
        } else {
            None
        };

        let date_format = if let Some(fmt) = explicit_format {
            fmt
        } else if let Some(fmt) = obs_daily
            .as_ref()
            .and_then(|c| c.format.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            from_obsidian = true;
            fmt.to_string()
        } else {
            DEFAULT_DATE_FORMAT.to_string()
        };

        let template_file = if !settings.template_file.is_empty() {
            Some(settings.template_file.clone())
        } else if let Some(tpl) = obs_daily
            .as_ref()
            .and_then(|c| c.template.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            from_obsidian = true;
            Some(tpl.to_string())
        } else {
            None
        };

        let templates_folder = if !settings.templates_folder.is_empty() {
            let norm = normalize_folder_setting(&settings.templates_folder);
            (!norm.is_empty()).then_some(norm)
        } else {
            obs_templates
                .as_ref()
                .and_then(|c| c.folder.as_deref())
                .map(normalize_folder_setting)
                .filter(|s| !s.is_empty())
        };

        let template_date_format = obs_templates
            .as_ref()
            .and_then(|c| c.date_format.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("YYYY-MM-DD")
            .to_string();

        let template_time_format = obs_templates
            .as_ref()
            .and_then(|c| c.time_format.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("HH:mm")
            .to_string();

        let templates = build_template_list(
            settings,
            workspace,
            template_file.as_deref(),
            templates_folder.as_deref(),
            &date_format,
            zh,
        );

        Self {
            badge_style: settings.badge_style,
            daily_folder,
            date_format,
            templates_folder,
            template_date_format,
            template_time_format,
            templates,
            week_starts_on: settings.week_starts_on,
            allow_future_dates: settings.allow_future_dates,
            confirm_before_create: settings.confirm_before_create,
            from_obsidian,
        }
    }

    pub fn primary_template(&self) -> &TemplateEntry {
        &self.templates[0]
    }

    pub fn template_at(&self, index: usize) -> &TemplateEntry {
        self.templates.get(index).unwrap_or(&self.templates[0])
    }

    pub fn default_extension(&self) -> String {
        extract_explicit_extension(&self.date_format).unwrap_or_else(|| "md".to_string())
    }

    pub fn target_relative_path(
        &self,
        entry: &TemplateEntry,
        date: NaiveDate,
        zh: bool,
    ) -> Result<PathBuf, String> {
        let fmt = entry.format.as_deref().unwrap_or(&self.date_format).trim();
        let (fmt_stem, explicit_ext) = split_explicit_extension(fmt);
        let formatted_stem = format_path_date(fmt_stem, date, zh);
        let trimmed = formatted_stem.trim().trim_start_matches(['/', '\\']);
        if trimmed.is_empty() {
            return Err("Date format produced an empty file path.".to_string());
        }

        let with_ext = if let Some(ext) = explicit_ext {
            format!("{trimmed}.{ext}")
        } else {
            let ext = entry.effective_extension(&self.default_extension());
            let suffix = if entry.auto_suffix {
                let sanitized = sanitize_filename_segment(&entry.name);
                if sanitized.is_empty() {
                    String::new()
                } else {
                    format!("-{sanitized}")
                }
            } else {
                String::new()
            };
            format!("{trimmed}{suffix}.{ext}")
        };

        let folder = entry.folder.as_deref().unwrap_or(&self.daily_folder);
        let mut rel = PathBuf::new();
        if !folder.is_empty() {
            rel.push(folder);
        }
        rel.push(with_ext);
        validate_relative_path(&rel)?;
        Ok(rel)
    }

    pub fn target_path(
        &self,
        workspace: &Path,
        entry: &TemplateEntry,
        date: NaiveDate,
        zh: bool,
    ) -> Result<PathBuf, String> {
        let rel = self.target_relative_path(entry, date, zh)?;
        Ok(workspace.join(rel))
    }

    /// Resolve a target path for explicitly creating a NEW file on `date` with `entry`.
    /// If the primary target path already exists, appends `-2`, `-3`, ... before the extension
    /// so right-clicking a date never overwrites an existing file.
    pub fn allocate_new_target_path(
        &self,
        workspace: &Path,
        entry: &TemplateEntry,
        date: NaiveDate,
        zh: bool,
    ) -> Result<PathBuf, String> {
        let base = self.target_path(workspace, entry, date, zh)?;
        if !base.exists() {
            return Ok(base);
        }
        let parent = base
            .parent()
            .ok_or_else(|| "Target path has no parent directory.".to_string())?;
        let stem = base
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| "Target path has invalid file stem.".to_string())?;
        let ext = base.extension().and_then(|s| s.to_str());
        for idx in 2..=999 {
            let candidate_name = match ext {
                Some(ext) if !ext.is_empty() => format!("{stem}-{idx}.{ext}"),
                _ => format!("{stem}-{idx}"),
            };
            let candidate = parent.join(candidate_name);
            if !candidate.exists() {
                return Ok(candidate);
            }
        }
        Err("Too many files already exist for this date.".to_string())
    }

    pub fn daily_stem_relative(&self, date: NaiveDate, zh: bool) -> Result<PathBuf, String> {
        let (fmt_stem, _) = split_explicit_extension(self.date_format.trim());
        let formatted = format_path_date(fmt_stem, date, zh);
        let trimmed = formatted.trim().trim_start_matches(['/', '\\']);
        if trimmed.is_empty() {
            return Err("Date format produced an empty file path.".to_string());
        }
        let mut rel = PathBuf::new();
        if !self.daily_folder.is_empty() {
            rel.push(&self.daily_folder);
        }
        rel.push(trimmed);
        validate_relative_path(&rel)?;
        Ok(rel)
    }

    pub fn resolve_template_file_path(
        &self,
        workspace: &Path,
        raw: &str,
    ) -> Result<PathBuf, String> {
        let cleaned = raw.trim().trim_start_matches(['/', '\\']);
        if cleaned.is_empty() {
            return Err("Template path is empty.".to_string());
        }
        let rel = PathBuf::from(cleaned);
        validate_relative_path(&rel)?;
        let exact = workspace.join(&rel);
        if exact.is_file() {
            return Ok(exact);
        }
        if extract_explicit_extension(cleaned).is_none() {
            let with_md = PathBuf::from(format!("{cleaned}.md"));
            validate_relative_path(&with_md)?;
            let candidate = workspace.join(with_md);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        Ok(exact)
    }

    /// Collect all existing files associated with each date in `dates`,
    /// caching `read_dir` calls per parent directory.
    pub fn files_for_grid(
        &self,
        dates: &[NaiveDate],
        workspace: Option<&Path>,
        selected_template_idx: usize,
        zh: bool,
    ) -> HashMap<NaiveDate, Vec<PathBuf>> {
        let mut result: HashMap<NaiveDate, Vec<PathBuf>> = HashMap::new();
        let Some(ws) = workspace else {
            return result;
        };

        let mut dir_cache: HashMap<PathBuf, Vec<(String, PathBuf, bool)>> = HashMap::new();

        for &date in dates {
            let mut found: Vec<PathBuf> = Vec::new();
            let mut seen: HashSet<PathBuf> = HashSet::new();

            // 1. Primary / selected template target first so ordering is predictable.
            let selected = self.template_at(selected_template_idx);
            if let Ok(path) = self.target_path(ws, selected, date, zh)
                && path.is_file()
                && seen.insert(path.clone())
            {
                found.push(path);
            }

            // 2. All configured templates' resolved paths for this date.
            for tpl in &self.templates {
                if let Ok(path) = self.target_path(ws, tpl, date, zh)
                    && path.is_file()
                    && seen.insert(path.clone())
                {
                    found.push(path);
                }
            }

            // 3. Companion/variant files in the daily folder matching the day's stem
            // (any extension: .md, .txt, .sql, .json, .py, etc., plus `<stem>/` dir).
            if let Ok(stem_rel) = self.daily_stem_relative(date, zh) {
                let stem_abs = ws.join(&stem_rel);
                if let (Some(parent), Some(stem)) = (
                    stem_abs.parent(),
                    stem_abs.file_name().and_then(|s| s.to_str()),
                ) {
                    let entries = read_dir_cached(&mut dir_cache, parent);
                    for (name, path, is_dir) in entries {
                        if name.starts_with('.') {
                            continue;
                        }
                        if is_dir {
                            if name == stem {
                                let sub_entries = read_dir_cached(&mut dir_cache, &path);
                                for (sub_name, sub_path, sub_is_dir) in sub_entries {
                                    if !sub_is_dir
                                        && !sub_name.starts_with('.')
                                        && seen.insert(sub_path.clone())
                                    {
                                        found.push(sub_path);
                                    }
                                }
                            }
                        } else if filename_matches_day_stem(&name, stem)
                            && seen.insert(path.clone())
                        {
                            found.push(path);
                        }
                    }
                }
            }

            if found.len() > 1 {
                // Keep index 0 if it's the selected template's exact target; sort the rest.
                let selected_target = self.target_path(ws, selected, date, zh).ok();
                let keep_first = selected_target
                    .as_ref()
                    .is_some_and(|p| found.first() == Some(p));
                if keep_first {
                    found[1..].sort();
                } else {
                    found.sort();
                }
            }

            if !found.is_empty() {
                result.insert(date, found);
            }
        }

        result
    }

    pub fn watch_patterns(&self) -> Vec<String> {
        let mut patterns = Vec::new();
        let mut seen = HashSet::new();

        let mut push_folder = |folder: &str| {
            let pat = if folder.is_empty() {
                "**/*".to_string()
            } else {
                format!("{}/**/*", folder.trim_end_matches('/'))
            };
            if seen.insert(pat.clone()) {
                patterns.push(pat);
            }
        };

        push_folder(&self.daily_folder);
        for tpl in &self.templates {
            if let Some(folder) = tpl.folder.as_deref() {
                push_folder(folder);
            }
        }
        if let Some(tpl_dir) = self.templates_folder.as_deref() {
            push_folder(tpl_dir);
        }
        for meta in [
            ".winc-calendar.json",
            ".obsidian/daily-notes.json",
            ".obsidian/templates.json",
        ] {
            if seen.insert(meta.to_string()) {
                patterns.push(meta.to_string());
            }
        }
        patterns.truncate(64);
        patterns
    }
}

fn read_dir_cached(
    cache: &mut HashMap<PathBuf, Vec<(String, PathBuf, bool)>>,
    dir: &Path,
) -> Vec<(String, PathBuf, bool)> {
    if let Some(entries) = cache.get(dir) {
        return entries.clone();
    }
    let mut list = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            list.push((name, path, is_dir));
        }
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    cache.insert(dir.to_path_buf(), list.clone());
    list
}

fn filename_matches_day_stem(filename: &str, stem: &str) -> bool {
    if filename == stem {
        return true;
    }
    let Some(rest) = filename.strip_prefix(stem) else {
        return false;
    };
    matches!(rest.chars().next(), Some('.' | '-' | '_' | ' '))
}

fn build_template_list(
    settings: &PluginSettings,
    workspace: Option<&Path>,
    default_template_file: Option<&str>,
    templates_folder: Option<&str>,
    default_date_format: &str,
    zh: bool,
) -> Vec<TemplateEntry> {
    let mut entries: Vec<TemplateEntry> = Vec::new();
    let mut seen_files: HashSet<String> = HashSet::new();

    // 1. Primary default template
    let primary = if let Some(file) = default_template_file {
        let norm = normalize_rel_path_key(file);
        seen_files.insert(norm);
        let name = Path::new(file)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(if zh { "默认模板" } else { "Default" })
            .to_string();
        TemplateEntry {
            name,
            folder: None,
            format: None,
            source: TemplateSource::File(file.to_string()),
            auto_suffix: false,
        }
    } else if !settings.default_template_content.trim().is_empty() {
        TemplateEntry {
            name: if zh {
                "自定义默认模板".to_string()
            } else {
                "Custom Default".to_string()
            },
            folder: None,
            format: None,
            source: TemplateSource::Inline(settings.default_template_content.clone()),
            auto_suffix: false,
        }
    } else {
        TemplateEntry {
            name: if zh {
                "默认模板（内置）".to_string()
            } else {
                "Default (Built-in)".to_string()
            },
            folder: None,
            format: None,
            source: TemplateSource::BuiltIn,
            auto_suffix: false,
        }
    };
    let primary_ext = primary.effective_extension(
        extract_explicit_extension(default_date_format)
            .as_deref()
            .unwrap_or("md"),
    );
    entries.push(primary);

    // 2. Workspace `.winc-calendar.json` templates
    if let Some(ws) = workspace {
        let ws_cfg = ws.join(".winc-calendar.json");
        if let Ok(raw) = fs::read_to_string(&ws_cfg)
            && let Ok(parsed) = serde_json::from_str::<WorkspaceCalendarFile>(&raw)
        {
            let specs = match parsed {
                WorkspaceCalendarFile::List(list) => list,
                WorkspaceCalendarFile::Object { templates } => templates,
            };
            append_specs(&mut entries, &mut seen_files, specs);
        }
    }

    // 3. Winc setting `customTemplates` (JSON or pipe-delimited lines)
    let custom_specs = parse_custom_templates(&settings.custom_templates, workspace);
    append_specs(&mut entries, &mut seen_files, custom_specs);

    // 4. Auto-discovered template files inside `templatesFolder` (any extension)
    if let (Some(ws), Some(folder)) = (workspace, templates_folder) {
        let rel = PathBuf::from(folder);
        if validate_relative_path(&rel).is_ok() {
            let abs_dir = ws.join(&rel);
            let mut discovered = Vec::new();
            collect_template_files(&abs_dir, &rel, 0, &mut discovered);
            discovered.sort();
            for rel_file in discovered {
                let rel_str = rel_file.to_string_lossy().replace('\\', "/");
                let key = normalize_rel_path_key(&rel_str);
                if !seen_files.insert(key) {
                    continue;
                }
                let name = rel_file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&rel_str)
                    .to_string();
                let ext = extract_explicit_extension(&rel_str).unwrap_or_else(|| "md".to_string());
                let auto_suffix = ext.eq_ignore_ascii_case(&primary_ext);
                entries.push(TemplateEntry {
                    name,
                    folder: None,
                    format: None,
                    source: TemplateSource::File(rel_str),
                    auto_suffix,
                });
            }
        }
    }

    entries
}

fn append_specs(
    entries: &mut Vec<TemplateEntry>,
    seen_files: &mut HashSet<String>,
    specs: Vec<CustomTemplateSpec>,
) {
    for spec in specs {
        let name = spec.name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let folder = spec
            .folder
            .as_deref()
            .map(normalize_folder_setting)
            .filter(|s| !s.is_empty());
        let format = spec
            .format
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let source = if let Some(content) = spec.content {
            TemplateSource::Inline(content)
        } else if let Some(tpl) = spec
            .template
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            seen_files.insert(normalize_rel_path_key(tpl));
            TemplateSource::File(tpl.to_string())
        } else {
            TemplateSource::Inline(String::new())
        };
        let auto_suffix = format.is_none() && folder.is_none();
        entries.push(TemplateEntry {
            name,
            folder,
            format,
            source,
            auto_suffix,
        });
    }
}

fn parse_custom_templates(raw: &str, workspace: Option<&Path>) -> Vec<CustomTemplateSpec> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        if let Ok(parsed) = serde_json::from_str::<WorkspaceCalendarFile>(trimmed) {
            return match parsed {
                WorkspaceCalendarFile::List(list) => list,
                WorkspaceCalendarFile::Object { templates } => templates,
            };
        }
        return Vec::new();
    }

    let mut specs = Vec::new();
    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        match parts.as_slice() {
            [only] => {
                let name = Path::new(only)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(only)
                    .to_string();
                specs.push(CustomTemplateSpec {
                    name,
                    folder: None,
                    format: None,
                    template: Some((*only).to_string()),
                    content: None,
                });
            }
            [name, second] => {
                let looks_like_format =
                    (second.contains("YYYY") || second.contains("MM") || second.contains("DD"))
                        && workspace.is_none_or(|ws| !ws.join(second).is_file());
                if looks_like_format {
                    specs.push(CustomTemplateSpec {
                        name: (*name).to_string(),
                        folder: None,
                        format: Some((*second).to_string()),
                        template: None,
                        content: None,
                    });
                } else {
                    specs.push(CustomTemplateSpec {
                        name: (*name).to_string(),
                        folder: None,
                        format: None,
                        template: Some((*second).to_string()),
                        content: None,
                    });
                }
            }
            [name, format, template] => {
                specs.push(CustomTemplateSpec {
                    name: (*name).to_string(),
                    folder: None,
                    format: (!format.is_empty()).then(|| (*format).to_string()),
                    template: (!template.is_empty()).then(|| (*template).to_string()),
                    content: None,
                });
            }
            [name, folder, format, template, ..] => {
                specs.push(CustomTemplateSpec {
                    name: (*name).to_string(),
                    folder: (!folder.is_empty()).then(|| (*folder).to_string()),
                    format: (!format.is_empty()).then(|| (*format).to_string()),
                    template: (!template.is_empty()).then(|| (*template).to_string()),
                    content: None,
                });
            }
            [] => {}
        }
    }
    specs
}

fn collect_template_files(abs_dir: &Path, rel_dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 || out.len() >= 100 {
        return;
    }
    let Ok(rd) = fs::read_dir(abs_dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if out.len() >= 100 {
            break;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let next_rel = rel_dir.join(&name);
        if ft.is_dir() {
            collect_template_files(&entry.path(), &next_rel, depth + 1, out);
        } else if ft.is_file() {
            out.push(next_rel);
        }
    }
}

fn normalize_rel_path_key(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("./")
        .trim_start_matches(['/', '\\'])
        .replace('\\', "/")
}

fn sanitize_filename_segment(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => c,
        })
        .collect::<String>()
        .trim_matches(['-', ' '])
        .to_string()
}

/// Split off a trailing real file extension (e.g. `.sql`, `.md`), keeping numeric date
/// segments such as `2026.12.28` intact.
fn split_explicit_extension(path_like: &str) -> (&str, Option<String>) {
    if let Some(ext) = extract_explicit_extension(path_like)
        && let Some(stem) = path_like.strip_suffix(&format!(".{ext}"))
        && !stem.is_empty()
    {
        return (stem, Some(ext));
    }
    (path_like, None)
}

/// Extract an explicit file extension (e.g. "md", "sql", "py"), avoiding numeric date
/// segments such as "2026.12.28" where ".28" is not an extension.
pub fn extract_explicit_extension(path_like: &str) -> Option<String> {
    let file_name = Path::new(path_like).file_name()?.to_str()?;
    let ext = Path::new(file_name).extension()?.to_str()?;
    if ext.is_empty() || ext.len() > 12 {
        return None;
    }
    if ext.chars().all(|c| c.is_ascii_alphanumeric())
        && ext.chars().any(|c| c.is_ascii_alphabetic())
    {
        Some(ext.to_string())
    } else {
        None
    }
}

fn normalize_folder_setting(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(['/', '\\']);
    if trimmed.is_empty() || trimmed == "." {
        String::new()
    } else {
        trimmed.replace('\\', "/")
    }
}

pub fn validate_relative_path(path: &Path) -> Result<(), String> {
    if path.is_absolute() {
        return Err(format!(
            "Path must stay inside workspace: {}",
            path.display()
        ));
    }
    let mut has_normal = false;
    for comp in path.components() {
        match comp {
            Component::Normal(_) => has_normal = true,
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Path cannot escape workspace: {}", path.display()));
            }
        }
    }
    if !has_normal {
        return Err("Path cannot be empty.".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("winc-calendar-test-{name}-{nonce}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resolves_obsidian_daily_notes_and_discovers_templates_folder() {
        let dir = make_temp_dir("obs");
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
        fs::write(dir.join("90-templates/每日草稿模板.md"), "# {{date}}").unwrap();
        fs::write(dir.join("90-templates/query.sql"), "-- {{date}}\nSELECT 1;").unwrap();

        let cfg = EffectiveConfig::resolve(&PluginSettings::default(), Some(&dir), true);
        assert!(cfg.from_obsidian);
        assert_eq!(cfg.daily_folder, "01-daily");
        assert_eq!(cfg.date_format, "YYYY/MM/DD");
        assert_eq!(cfg.templates.len(), 2);
        assert_eq!(cfg.templates[0].name, "每日草稿模板");
        assert_eq!(cfg.templates[1].name, "query");

        let date = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(
            cfg.target_relative_path(&cfg.templates[0], date, true)
                .unwrap(),
            PathBuf::from("01-daily/2026/12/04.md")
        );
        assert_eq!(
            cfg.target_relative_path(&cfg.templates[1], date, true)
                .unwrap(),
            PathBuf::from("01-daily/2026/12/04.sql")
        );

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_pipe_and_json_custom_templates_for_any_type() {
        let dir = make_temp_dir("custom");
        let settings = PluginSettings {
            daily_folder: "work".to_string(),
            date_format: "YYYY-MM-DD".to_string(),
            custom_templates: "\
# comment
SQL查询 | YYYY/MM/DD-query.sql | templates/query.sql
Python脚本 | scripts | YYYY-MM-DD.py | templates/main.py"
                .to_string(),
            ..PluginSettings::default()
        };
        let cfg = EffectiveConfig::resolve(&settings, Some(&dir), true);
        assert_eq!(cfg.templates.len(), 3);
        let date = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        assert_eq!(
            cfg.target_relative_path(&cfg.templates[1], date, true)
                .unwrap(),
            PathBuf::from("work/2026/12/28-query.sql")
        );
        assert_eq!(
            cfg.target_relative_path(&cfg.templates[2], date, true)
                .unwrap(),
            PathBuf::from("scripts/2026-12-28.py")
        );

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn counts_multiple_files_per_day_without_false_positives() {
        let dir = make_temp_dir("counts");
        fs::create_dir_all(dir.join("01-daily/2026/12")).unwrap();
        fs::write(dir.join("01-daily/2026/12/02.md"), "day 2").unwrap();
        fs::write(dir.join("01-daily/2026/12/28.md"), "day 28 note").unwrap();
        fs::write(dir.join("01-daily/2026/12/28-meeting.md"), "day 28 meeting").unwrap();
        fs::write(dir.join("01-daily/2026/12/28.sql"), "SELECT 1;").unwrap();
        fs::write(dir.join("01-daily/2026/12/Gemini4 API Key.md"), "unrelated").unwrap();

        let settings = PluginSettings {
            daily_folder: "01-daily".to_string(),
            date_format: "YYYY/MM/DD".to_string(),
            use_obsidian_config: false,
            ..PluginSettings::default()
        };
        let cfg = EffectiveConfig::resolve(&settings, Some(&dir), true);
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let d28 = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let d29 = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();

        let map = cfg.files_for_grid(&[d2, d28, d29], Some(&dir), 0, true);
        assert_eq!(map.get(&d2).map(Vec::len), Some(1));
        assert_eq!(map.get(&d28).map(Vec::len), Some(3));
        assert_eq!(map.get(&d29), None);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_parent_traversal() {
        let settings = PluginSettings {
            daily_folder: "../escape".to_string(),
            ..PluginSettings::default()
        };
        let cfg = EffectiveConfig::resolve(&settings, None, true);
        let date = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        assert!(
            cfg.target_relative_path(cfg.primary_template(), date, true)
                .is_err()
        );
    }

    #[test]
    fn defaults_to_calendar_folder_and_supports_custom_date_format() {
        let dir = make_temp_dir("defaults");
        let cfg = EffectiveConfig::resolve(&PluginSettings::default(), Some(&dir), true);
        assert!(!cfg.from_obsidian);
        assert_eq!(cfg.daily_folder, "calendar");
        assert_eq!(cfg.date_format, "YYYY-MM-DD");
        assert!(cfg.confirm_before_create);

        let custom_settings = PluginSettings {
            date_format: "custom".to_string(),
            custom_date_format: "YYYY/MM/[W]-DD.txt".to_string(),
            ..PluginSettings::default()
        };
        let cfg_custom = EffectiveConfig::resolve(&custom_settings, Some(&dir), true);
        assert_eq!(cfg_custom.date_format, "YYYY/MM/[W]-DD.txt");
        let d = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        assert_eq!(
            cfg_custom
                .target_relative_path(cfg_custom.primary_template(), d, true)
                .unwrap(),
            PathBuf::from("calendar/2026/12/W-28.txt")
        );

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn distinguishes_real_extensions_from_dotted_dates() {
        assert_eq!(extract_explicit_extension("2026.12.28"), None);
        assert_eq!(
            extract_explicit_extension("2026.12.28.sql"),
            Some("sql".to_string())
        );
        assert_eq!(
            extract_explicit_extension("YYYY/MM/DD.txt"),
            Some("txt".to_string())
        );
    }
}
