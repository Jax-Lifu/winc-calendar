# Changelog

## 0.3.0

- Disable future dates by default (`allowFutureDates: false`), dimming future cells and locking next-month navigation past the current month.
- Switch calendar grid to native macOS CoreGraphics/CoreText `canvas` (`winc/canvasFrame`) when supported by Winc, enabling true left-click (open existing or create) and right-click (create new file from active template without overwriting existing files).

## 0.2.1

- Default folder changed to `calendar`; remove personal defaults/placeholders while retaining optional `.obsidian/daily-notes.json` and `.obsidian/templates.json` compatibility.
- Change `dateFormat` to a common-format dropdown (`YYYY-MM-DD`, `YYYY/MM/DD`, `YYYY/MM/YYYY-MM-DD`, `YYYY/YYYY-MM-DD`, `YYYYMMDD`, `custom`) paired with a conditional `customDateFormat` input field.
- Default `confirmBeforeCreate` to `true` so creating a missing file asks for confirmation first.

## 0.2.0

- Support switching day badges between green dot (`dot`) and small file-count number (`count`) in both settings and the panel toolbar.
- Support customizable templates of any file type via `templatesFolder`, `customTemplates` (line or JSON), `.winc-calendar.json`, and `defaultTemplateContent`, with in-panel template switcher and multi-file day list.

## 0.1.0

- Initial release with right-panel monthly calendar, template-based daily note creation, and automatic `.obsidian/daily-notes.json` compatibility.
