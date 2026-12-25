# 模型文件

## 两类模型

- `.qmodel`：状态机与代码生成模型，包含 package、class、attribute、operation、statechart 以及 `<file>` 模板。
- `.umodel`：UML 结构与关系模型，包含 package、subsystem、component、interface、attribute、operation、dependency、realize。
- 一个项目通常保持一份 `.qmodel` 和一份 `.umodel`；一个 `.qmodel` 可以包含多个 package 和多个 class。
- 磁盘上的模型文本是唯一权威源。应用内修改在工作副本中进行，`Ctrl-S` 成功写入后才成为新的权威内容。

## QModel

### 结构

- 根节点为 `<model format="qmodel-1" framework="qpc|qpcpp" codegen="C|Rust">`。
- package 可嵌套，包含 class、attribute、operation。
- class 可包含 attribute、operation，最多一个 statechart。
- class operation 可带 `receiver="ref_mut|ref|value|none"`，缺省 `ref_mut`；`receiver` 只属于 class operation，和 `visibility`、`modifiers` 正交。
- class 内 attribute 与 operation 分属不同命名空间，可以同名；同一类成员内部仍不可重名。
- statechart 包含 `initial` 和状态；state 可包含 prologue、entry、exit、initial、history、tran 及子状态。
- transition 可包含 trigger、target、via、action，以及 `choice` / `else` 条件分支。
- `<file path="...">` 定义生成目标，`<text>` 中是代码生成模板。

### 状态机约束

- 每个 statechart 恰好一个顶层 `initial`。
- 所有 target 必须指向同一 statechart 内的状态；跨状态机引用非法。
- history 只能位于有子状态的复合状态内，且 target 必须是该状态的后代。
- 同一状态内 trigger 不可重复；`CATCH_ALL` 不能与其他 trigger 混用。
- `choice` 必须恰好包含一个 `guard`；`else` 必须是同级最后一个且最多一个；分支不能同时设置 target 和嵌套分支。
- 状态必须可达；定义顺序按父状态到子状态的树序遍历。

### 编辑

- 一个 class 已有 statechart 时，`New Statechart` 被禁用。
- transition 的 `Trigger`、`Target`、`Action` 在 Inspector 中编辑；choice branch 的 `Guard` 与 `Action` 同样在 Inspector 中编辑。
- entry/exit 是 state 的固定子项，可清空内容使其从渲染图消失。
- 生成的私有 HSM 源文件与模型中的 `<file>` 模板保持一致；模型修改后需要重新生成。

## UModel

### 元素层级

- `package`：组织边界，可包含 package、subsystem、component、interface、note。
- `subsystem`：可包含 subsystem、component、interface、note。
- `component`：可包含 component、interface、note。
- `interface`：包含 attribute、operation、note，并带 `role="provides|requires"`。
- `attribute` 可带 name/type；`operation` 可带 name/type，以及 note/code。

### 关系与所有权

- `dependency` / `realize` 写在**源元素内部**，源路径由父元素推导，不再单独写 `from`。
- `dependency` 可位于 package、subsystem、component、interface 内。
- `realize` 只能位于 subsystem、component 内；interface 和 package 不允许拥有 realize。
- `dependency` 的目标可以是 component、interface 或 subsystem。
- `realize` 的目标只能是 interface。
- `to` 可以缺省，表示关系尚未绑定目标；空字符串 `to=""` 非法。未绑定关系仍显示在 Outline/渲染视图中，但不生成关系连线。
- 关系的 `to` 必须是当前文档中可解析的合法目标；可在 Inspector 的 `Target` 下拉框中选择合法目标或 `(none)`。
- `dependency` 与 `realize` 可以在规则允许时通过 Inspector 的 `Kind` 下拉框互相转换；不满足 owner/target 约束的转换会被拒绝。
- `interface` 的 `role` 在 Inspector 中以 `provides` / `requires` 下拉框编辑；缺省显示 `provides`。

### 类型转换

`package`、`subsystem`、`component` 可在 Inspector 的 `Kind` 中转换，转换前会检查：

- 父容器是否允许目标类型；
- 当前子元素是否都能被目标类型容纳；
- 如果元素是 dependency/realize 的目标，则不能转换为 package。

例如 component 不能容纳 subsystem/package；interface 不是可转换类型。

## 格式与校验

- 模型保存时按 canonical 形式输出；块内容使用 CDATA。
- 解析、引用解析、重复名称、状态机规则和关系规则会生成诊断。
- 模型文件中的非法文本不会被自动修复；错误显示在 INFO 栏与状态栏。
- `.umodel` 只做结构与关系建模，不参与代码生成。
