# 日历日记（Winc 右侧面板插件）

在 Winc 右侧面板中提供类似 Obsidian 日历插件的月历视图，支持任意类型的自定义模板：

- **日期标记可选**：支持在设置或面板顶部一键切换 **绿标（圆点）** 或 **小号数字（显示当天文件数量）**
- **通用自定义模板（不限笔记/扩展名）**：
  - 自动扫描模板目录（`templatesFolder`，默认自动继承 `.obsidian/templates.json`）中的任意类型文件（`.md`、`.txt`、`.sql`、`.json`、`.py`、`.rs` 等），并在面板下拉框中直接切换
  - 支持在设置项 `customTemplates` 或工作区 `.winc-calendar.json` 中定义多套模板（自定义输出目录、日期路径格式、模板文件或内联内容）
  - 支持 `defaultTemplateContent` 直接编辑默认模板内容；支持占位符 `{{date}}`、`{{date:YYYY-MM-DD}}`、`{{time}}`、`{{time:HH:mm}}`、`{{title}}`、`{{filename}}`、`{{ext}}`
- **单/多文件交互**：当天有 1 个匹配文件时点击直接打开；当天有多个文件或切换了其他模板时，在日历下方展示当天文件列表与「用当前模板新建」入口

## 自定义模板示例

在插件设置「自定义多套模板」中每行写一条：

```text
会议记录 | YYYY-MM-DD-会议.md | templates/meeting.md
SQL草稿 | YYYY-MM-DD.sql | templates/query.sql
Python脚本 | scripts | YYYY-MM-DD.py | templates/script.py
```

或在工作区根目录创建 `.winc-calendar.json`（支持多行内联 `content`）：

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
