# 使用说明

## 启动与打开

- `sm_hub` 不带参数启动图形界面，通过 Open / New / Save As 操作模型文件。
- `sm_hub <MODEL>` 直接打开指定的 `.qmodel` 或 `.umodel`。
- 首个参数是 `check`、`generate`、`help`、`--help`、`-h` 或以 `-` 开头时进入无界面 CLI；普通模型路径仍进入 GUI。

## 界面

- **Outline**：左侧模型树，显示 package、class、statechart、文件模板和 UML 元素；支持折叠、选择和拖拽。
- **渲染窗口**：中央浮动窗口区域。QModel 的每个 statechart 拥有独立窗口；UModel 整份模型共用一个渲染窗口。窗口可拖动、缩放、前置，多个窗口级联排列。
- **Inspector**：右侧编辑面，按当前选中节点显示属性、关系目标、角色和文档字段；底部固定显示 INFO 诊断栏。
- **状态栏**：底部显示当前文件、格式、保存状态、诊断摘要和最近一次代码生成状态。

首次打开渲染窗口时不会预选顶层元素，显示为无聚焦、无衰减状态；显式点击元素后才进入焦点高亮。状态机/结构实体名称保持全亮，其余行按焦点关系衰减。

## 编辑与快捷键

- `Ctrl-S`：提交 Inspector 中尚未提交的字段并保存到权威模型文件。
- `Ctrl-Z` / `Ctrl-Y`：单步撤销/重做；同步模型文本时保留编辑器的光标、选区与滚动位置。
- `Esc`：清空选择并清除 hover/焦点衰减，恢复全亮。
- Outline 右键菜单：按当前元素类型添加或删除元素；QModel 支持 package/class/statechart/attribute/operation/state/transition/choice branch，UModel 支持 package/subsystem/component/interface/attribute/operation/dependency/realize。
- Outline 中的文件/目录可拖拽调整层级；上移/下移通过工具栏按钮执行。
- QModel 状态图支持通过右键添加 choice branch，并在 Inspector 中编辑 `Guard`、`Action`；transition 可编辑 `Trigger`、`Target`、`Action`。
- UModel 的 `Kind`、`Role`、`Target` 等字段使用下拉框；`dependency` / `realize` 可在规则允许时互相转换。
- QModel 的非目录 `<file>` 模板可在独立源码编辑窗口中修改；编辑窗口支持按后缀识别 C/Rust 语法高亮，Ctrl-S 保存回模型。

## 诊断与错误

- 校验诊断在 Inspector 底部 INFO 栏显示，内容不自动换行；状态栏同步显示诊断数量与首条错误摘要。
- QModel 中存在格式错误的转换会在渲染窗口以红色虚线标记。
- 模型即使存在诊断也仍可打开查看；CLI `check` 发现 error 时返回失败退出码。
- 诊断消息包含行号和严重级别；warn 不阻止模型打开，error 会阻止代码生成。

## 外部文件同步

sm_hub 监听当前模型文件所在目录：

- 原生文件系统事件触发后，经过短暂去抖再重新检查模型文件；保留低频兜底以覆盖 WSL2、网络文件系统或监听不可用的场景。
- **外部修改优先**：检测到磁盘内容变化时，重新加载权威文件，丢弃本地未保存修改、待提交字段、撤销/重做历史和字段错误。
- 保存前会检查磁盘基线；如果外部文件已变化，保存会被拒绝，磁盘内容保持不变，应用随后加载外部内容。
- 文件缺失或不可读时不会覆盖磁盘；读取/UTF-8 失败时保留本地文本并进入冲突状态。可读但校验不通过的外部文本仍会加载并显示诊断。
- 选择状态按稳定节点身份尽量保留；无法确认的节点会被清空。

## CLI

```text
sm_hub check <MODEL>...
sm_hub generate <MODEL> [--language c|rust]
sm_hub help
```

- `check`：校验一个或多个 `.qmodel` / `.umodel` 文件。无诊断时输出 `ok <path>`；存在 error 时返回退出码 1。
- `generate`：校验模型后按模板生成只读源码。模型存在 validation error 时拒绝生成。
- `--language c|rust`：只覆盖本次生成使用的目标语言，不修改模型文件中的 `codegen` 字段。
- `--`：结束选项解析，用于以 `-` 开头的模型路径。
- `help` / `--help` / `-h`：输出用法。
- 退出码：`0` 成功；`1` 校验或生成失败；`2` 参数错误。

生成产物路径相对于模型文件所在目录；生成文件为只读。`.umodel` 不参与代码生成。
