# 日历（Daily Calendar）

为 [Winc](https://github.com/DEEIX-AI/Winc) 打造的右侧面板月历插件：点击日期即可打开或按模板创建对应文件，支持任意文件类型的自定义模板，并兼容 Obsidian 配置。

## 主要功能

- **右侧面板月历**：
  - **macOS**：原生 CoreGraphics/CoreText 高清 Canvas 绘制，支持悬停高亮、左键打开已有文件或新建、右键按当前模板新建（自动分配 `-2`、`-3`… 避免覆盖已有文件）。
  - **Linux 与 Windows**：交互式 SVG 月历网格，支持点击打开或新建文件。
- **日期标记可选**：支持在设置或面板顶部一键切换 **绿标（圆点）** 或 **小号数字（显示当天文件数量）**。
- **安全默认项**：
  - 默认禁止选择未来日期（`allowFutureDates: false`）。
  - 默认开启新建前确认（`confirmBeforeCreate: true`）。
  - 默认输出目录为 `calendar`，日期路径格式支持常见预设及 `custom` 自定义输入。
- **通用自定义模板（不限笔记/扩展名）**：
  - 自动扫描模板目录（`templatesFolder`）内任意扩展名的模板文件，并在面板下拉框中直接切换。
  - 支持在 `customTemplates` 设置项或工作区 `.winc-calendar.json` 中定义多套模板。
  - 支持 `defaultTemplateContent` 内联默认模板，支持占位符 `{{date}}`、`{{date:YYYY-MM-DD}}`、`{{time}}`、`{{time:HH:mm}}`、`{{title}}`、`{{filename}}`、`{{ext}}`。
- **兼容 Obsidian 配置**：开启 `useObsidianConfig` 且对应项保持默认时，自动沿用 `.obsidian/daily-notes.json` 与 `.obsidian/templates.json`。

## 自定义模板示例

在插件设置「自定义多套模板」中每行写一条：

```text
会议记录 | YYYY-MM-DD-会议.md | templates/meeting.md
SQL草稿 | YYYY-MM-DD.sql | templates/query.sql
Python脚本 | scripts | YYYY-MM-DD.py | templates/script.py
```

或在工作区根目录创建 `.winc-calendar.json`：

```json
{
  "templates": [
    {
      "name": "SQL 笔记",
      "folder": "sql",
      "format": "YYYY/MM/DD-query.sql",
      "content": "-- Date: {{date:YYYY-MM-DD}}\nSELECT 1;\n"
    }
  ]
}
```

## 数据与隐私说明

- **读取**：仅读取当前已打开本地工作区内的相关目录与配置（配置的日记目录、模板目录、`.winc-calendar.json`，以及开启兼容选项时的 `.obsidian/daily-notes.json` 与 `.obsidian/templates.json`）。远程 SSH 工作区不会触发本地文件访问。
- **写入**：仅在你点击日期（并在开启确认时点击「创建并打开」）后，在工作区内配置的目录中新建文件；使用独占创建（`create_new(true)`），绝不覆盖已有文件。
- **网络**：完全离线运行，不向任何外部服务发送数据。
