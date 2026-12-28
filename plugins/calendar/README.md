# Daily Calendar

A monthly calendar right-panel plugin for [Winc](https://github.com/DEEIX-AI/Winc) that lets you browse, open, and create dated files using customizable templates for any file type, with optional Obsidian compatibility.

## Features

- **Right-panel monthly calendar**:
  - **macOS**: Retina native CoreGraphics/CoreText canvas with hover highlight, left-click (open existing file or create missing file), and right-click (always create a new file from the selected template using non-colliding `-2`, `-3`, … suffixes).
  - **Linux & Windows**: Interactive SVG calendar grid with click-to-open/create support.
- **Day badges**: Switch between a green dot (`dot`) and a small file-count number (`count`) in settings or directly from the panel toolbar.
- **Safe defaults**:
  - Future dates are disabled by default (`allowFutureDates: false`).
  - Confirmation before creating a missing file is enabled by default (`confirmBeforeCreate: true`).
  - Default output folder is `calendar` and date format offers common presets plus a `custom` Moment-style format input.
- **General-purpose templates (any file type)**:
  - Auto-discovers template files of any extension inside `templatesFolder`.
  - Supports multi-template definitions via `customTemplates` (pipe-delimited lines or JSON) and workspace `.winc-calendar.json`.
  - Supports inline `defaultTemplateContent` and placeholders: `{{date}}`, `{{date:FORMAT}}`, `{{time}}`, `{{time:FORMAT}}`, `{{title}}`, `{{filename}}`, `{{ext}}`.
- **Obsidian compatibility**: When `useObsidianConfig` is enabled and corresponding settings are left at their defaults, reads `.obsidian/daily-notes.json` and `.obsidian/templates.json`.

## Custom Template Examples

In **Settings → Plugins → Daily Calendar → Custom templates**, add one entry per line:

```text
Meeting | YYYY-MM-DD-meeting.md | templates/meeting.md
SQL Scratch | YYYY-MM-DD.sql | templates/query.sql
Python Script | scripts | YYYY-MM-DD.py | templates/script.py
```

Or create `.winc-calendar.json` in your workspace root:

```json
{
  "templates": [
    {
      "name": "SQL Scratch",
      "folder": "sql",
      "format": "YYYY/MM/DD-query.sql",
      "content": "-- Date: {{date:YYYY-MM-DD}}\nSELECT 1;\n"
    }
  ]
}
```

## Data & Privacy

- **Reads**: Only reads files inside the currently opened local workspace (configured daily/template directories, `.winc-calendar.json`, and—when `useObsidianConfig` is enabled—`.obsidian/daily-notes.json` and `.obsidian/templates.json`). Remote SSH workspaces are not accessed locally.
- **Writes**: Only creates new dated files inside the configured workspace directory when you click a date (and confirm if `confirmBeforeCreate` is enabled). Never overwrites existing files (`create_new(true)`).
- **Network**: None. The binary is completely offline and sends no data to any external service.
