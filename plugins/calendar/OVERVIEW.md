# Daily Calendar (Winc Right Panel Plugin)

Monthly calendar panel for Winc supporting both green-dot and file-count badges, plus custom templates for any file type:

- **Configurable day badges**: switch between a green dot (`dot`) and a small file-count number (`count`) in settings or directly from the panel bar
- **General-purpose custom templates**:
  - Auto-discovers templates of any extension inside `templatesFolder` (inherits `.obsidian/templates.json` when blank)
  - Supports multi-template definitions via `customTemplates` (pipe-delimited lines or JSON) and workspace `.winc-calendar.json`
  - Supports `defaultTemplateContent` and placeholders `{{date}}`, `{{date:FORMAT}}`, `{{time}}`, `{{time:FORMAT}}`, `{{title}}`, `{{filename}}`, `{{ext}}`
- **Multi-file days**: opens single matching files in one click; displays a per-day file picker and template creation button when multiple files or alternate templates exist
