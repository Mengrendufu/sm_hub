# sm_hub — 线性设计/状态机辅助工具

sm_hub 的目标是用同一套 **线性表示法**（无坐标，文本权威）统一承载
HSM 状态图与普通 UML 结构设计（package / subsystem / component / interface /
note / 依赖），降低人和 agent 用 UML 哲学沟通的成本。

当前阶段：组件化操作壳 + **HSM 真实解析/布局/渲染** 已接入，**`.umodel` UML 第一版**
（package / subsystem / component / interface / note + provides / requires / realizes 解析与线性层级视图）也已接入；
`crates/qmodel-core` 从 rs_statechart 迁入，C / Rust 代码生成已真实接入。

## 视觉风格

整体 UI 对齐 HSM 线性图视图的语言：**紧凑、简约、方方正正**。
- `src/style.rs` 在启动时通过 `Theme::update` 覆盖 gpui-component 全局主题：
  `radius/radius_lg/window_radius = 0`、关闭 shadow/focus ring、字体 17px/等宽 14px（HSM 图 14px）；
  配色改为暗灰高对比调：`#595959` 面板/画布/HSM 纸面底（避免白色刺眼）、`#f0f0f0` 主文字、
  `#9a9a9a` 细边框、`#484848` 静音画布底、`#7c7c7c` 选中/激活底色、`#f0a0a0` 危险色；
  按钮主色改浅灰 `#a6a6a6` + 深字 `#2b2b2b`，普通按钮 `#707070` + 亮字 `#f5f5f5`；
  HSM 图默认文字 `#f0f0f0`/次要 `#c0c0c0`、rail/连线浅红 `#e89a9a`/浅灰蓝 `#b8cce0`，
  模型大纲图标改浅灰调色；选中聚焦高亮琥珀 `#ffb020`、选中文字 `#ffd27f`、选中行底色加深；
- Toolbar / Explorer / Inspector / StatusBar 保持紧凑内边距，正文统一 `text_sm`（约 15px）、
  控件统一 `Size::Small`，去掉圆角与阴影；
- 浮动窗口为白底 1px 方框、26px 标题栏（激活 `#dbeafe` / 非激活 `#f0f2f5`、底部 1px 分隔线）、无圆角无阴影，
  画布 `#f0f2f5`；
- 控件（Button/Select/Input/Textarea/Dialog）随全局主题统一变为 0 圆角、紧凑尺寸。
- 系统窗口标题栏显示当前模型名：打开/新建/另存为后为 `<模型文件名> — sm_hub`，关闭后回到 `sm_hub`。

## 设计要点

- **组件 = GPUI Entity + typed event**：子组件只通过 props/method 输入、
  通过 `EventEmitter` 输出事件；没有全局 static inbox，没有全窗口 AppState。
- **Event / Effect 分离**：状态机 handler 同步、确定地改 ctx，副作用写到
  `ctx.effects`，由 Workspace 在 dispatch 后统一执行（打开对话框、保存、生成……）。
- **HSM 边界**：有 ≥2 个互斥模式 + 守卫转换 + 跨回调生命周期的流程才用 HSM；
  hover / focus / 输入框文本等瞬态留在组件本地或 gpui-component 组件里。
- **自举**：sm_hub 自己的状态机用 rs_statechart 作为外部设计工具建模。
  `models/*.qmodel` 是权威文本，生成的 Rust（目标 `rs_hsm_` 新 API）放
  `crates/app/src/machines/generated/`，只读。

## 目录

```text
crates/app/                    GPUI 应用（二进制 sm_hub）
  src/main.rs                  入口（gpui-kit init + open_window）
  src/shell/                   Workspace：编排、真实文档、对话框、快捷键、model codegen 语言记忆
  src/components/              Toolbar / ExplorerPane / WindowSpace / HsmDiagramPane /
                               UmlDiagramPane / FileEditorPane / InspectorPane / StatusBar
  src/winfile.rs               Windows 原生文件对话框（仅 Windows 编译）
  src/machines/mod.rs          生成模块声明
  src/machines/generated/      由 models/*.qmodel 生成的只读 Rust
crates/qmodel-core/            从 rs_statechart 迁入：xml / check / layout / ops / codegen
crates/umodel-core/            正交的 umodel-1 解析/校验/层级布局（package/subsystem/component/interface/note + relations）
crates/xtask/                  开发辅助：check / gen（调用本地 qmodel-core）
models/shell_flow.qmodel       窗口壳文档生命周期 HSM（含 dirty 守卫 + effects）
models/inspector_flow.qmodel   Inspector 编辑会话 HSM（idle/dirty/error + reset 继承）
models/architecture.umodel      第一版 UML 架构示例（provides / requires / realizes + notes）
run.sh / win.sh / win.ps1 / win.cmd   构建运行脚本（Linux / Windows）
```

## 自举工作流

```bash
cargo run -p xtask -- check      # 校验 models/*.qmodel（结构/引用/canonical）
cargo run -p xtask -- gen        # 重新生成 crates/app/src/machines/generated/*.rs（写后只读）
```

HSM 生成约定：每个 `.qmodel` 的 `<file><text>` 里除 `$declare_ao` / `$define_sm` 指令外，
还包含手写胶水（事件 enum、Effect enum、`ShellFlow`/`InspectorFlow` 包装、访问器、单测）；
生成后整个文件只读。`rs_hsm_` 使用本地 path 依赖 `../../../rs_hsm_`。

## 运行

### Windows（源码在 WSL，target 在 `%TEMP%\sm_hub_build`）

```bat
win.cmd                 :: cargo run -p sm_hub
win.cmd build
win.cmd test
```

或 `./win.sh`（WSL 里调用 Windows PowerShell 7）。

### Linux / WSL

```bash
./run.sh                # 使用仓库内 .sysroot 编译运行
```

`.sysroot/` 是从 rs_statechart 复制的用户态 GPUI Linux 依赖，`.gitignore` 已忽略。

## 布局

```text
Toolbar（顶部两行：第 1 行文件操作，第 2 行 Undo/Redo/Generate/Language）
├── ExplorerPane（最左：.qmodel 模型大纲）
├── InspectorPane（左二：属性修改栏）
└── WindowSpace（右侧：浮动窗口空间）
StatusBar（底部）
```

三栏用 gpui-component `h_resizable`，从左到右依次为 Outline | Inspector | WindowSpace，
前两栏可自由拖拽调整宽度（已去掉 160..340 / 220..480 的 size_range 限制，仅保留组件默认最小宽度），
WindowSpace 占据剩余空间。

### 左栏 Model Outline

解析树按单模型文件的实际层级组织（模型名显示在系统窗口标题栏，左栏不再重复显示路径）：

- **MODEL**：`package（可嵌套，含 attribute/operation）→ class（attribute/operation + SM(optional)）`；
  每行简化为「彩色图标 + 名称 + 灰色小字尾随」：
  `▣` 琥珀 package、`▢` 蓝 class、`◇` 青 attribute、`ƒ` 紫 operation、`◈` 红 SM；
  尾随灰字显示元信息（package/class、attribute/operation 类型、SM 的 evt，缺省回退为类型名）；
  仅 package/class 带折叠箭头，SM 只作为 class 下的可选叶子节点（不展开 state/initial/tran 等内部大纲），
  点击即可选中并打开对应 SM 窗口；class 没有 `<statechart>` 时就是普通类；节点 id 使用 layout row key，
  与 SM 窗口/Inspector 选择一致；
  右键菜单：package 可 `New Package` / `New Class`，class 可 `New Attribute`（弹框输入名称/类型，
  通过 `qmodel-core::ops` 的 `add_package` / `add_class` / `add_attribute` 改写模型，提交即保存并选中新节点）；
- **GENERATED FILES**：模型 `<file path>` 条目生成的目录树（尾部 `/` 为文件夹占位），
  层级用 1px `∟` 肘形连接线（末项收口、非末项贯穿）表示，每级缩进收紧到 10px，不再依赖深缩进和空白占位，
  右键菜单（gpui-component `ContextMenu`）：
  - 标题右键：`New File` / `New Folder`（模型根）；
  - 文件夹/文件右键：`New File` / `New Folder`（当前目录）/ `Delete`；
  增删通过 `qmodel-core::ops`（`add_file` / `add_folder` / `delete_file`）直接改写模型文本并入 Undo 栈，
  删除会清理选中态/Inspector 并关闭对应文件编辑窗口。

### 右侧 WindowSpace（浮动窗口）

- **SM 窗口（每个 `<statechart>` 一个）**：`HsmDiagramPane`，真实线性状态图渲染（移植 rs_statechart）：
  - 一个 `.qmodel` 仍是唯一权威模型；打开文档时按模型里的 `<statechart>` 自动为每个 SM 创建级联浮动窗口；
  - 每个窗口通过 `qmodel_core::layout::layout_statechart` 做**作用域布局**，只渲染该 class 的这个 SM
    （statechart 行、state、initial/history/tran、choice、entry/exit 等），lane 也在该 SM 内独立分配；
  - 行/缩进、state rail 与嵌套引导线、transition lane/箭头/共享 lane 汇合点、via history 标记、
    choice 菱形/分支、internal 方块、unresolved 标记、折叠三角；
  - 选中聚焦高亮：任意元素（state/tran/choice/initial/history/entry/exit/SM）被选中时，
    整行铺淡琥珀底 + 1.5px 琥珀描边 + 左侧 4px 强调条，文字变深琥珀；
    transition 的连线/箭头加粗到琥珀色（3.2px、更大箭头与白色遮罩），与默认蓝色连线明显区分；
    state rail 加粗为琥珀色，branch 菱形/连线加粗并填淡琥珀；
  - 绘制层级保证高亮不被覆盖：普通连线先画、选中的连线最后画（共享 lane 的白色遮罩不会擦掉
    选中线），汇合点随选中 lane 变琥珀色；选中行底色/描边/强调条与 state rail 在连线之上重绘；
  - 多个 SM 窗口可同时打开、各自拖动/缩放/折叠/独立滚动；左栏点击 SM/state/tran 节点会打开/置顶对应窗口；
  - 点击窗口内元素通过 `WindowSpaceEvent` 回传 Workspace，统一 Selection + Inspector；
  - 右键上下文菜单：
    - statechart 行及窗口空白处：只有 `Add Top State…`（弹框输入名称）；
    - top-initial 行：只有 `Set Top Initial` 子菜单（列出该 state machine 内全部 state，含嵌套 state，
      点击即设为目标；当前目标带勾选）；
    - 其余只保留删除：state `Delete State`、history `Delete History`、tran `Delete Transition`、
      choice/else `Delete Segment`、entry/exit `Delete Entry/Exit`、非顶层 initial `Delete Initial`；
- **File 窗口**：`FileEditorPane`（`Editor` 显示对应 `<file>` 模板文本），按路径各自一个窗口，由左栏文件节点按需打开；
  按文件后缀启用简单语法高亮：`.c` / `.h` → tree-sitter-c，`.rs` → tree-sitter-rust（gpui-kit 开启
  `tree-sitter-c` / `tree-sitter-rust` feature），高亮主题使用 `HighlightTheme::default_dark()`；其他后缀纯文本；
  关闭软换行（`soft_wrap(false)`），长行横向滚动；
  点击行 → 选中并联动 Inspector/大纲；点击折叠三角 → 折叠/展开并重排 layout；
- 窗口交互：标题栏拖动、**四边和四角**都可拖拽改大小（左/右/上/下边 + 四个角，右下角保留 `◢` 手柄）、
  点击置顶、`×` 关闭；关闭后可从左栏大纲节点重新打开；
- 打开/新建文档时重置为模型里所有 SM 窗口的级联堆叠；关闭文档清空；UML 暂搁置。

### 左二 Inspector（HSM 部分已接入）

- 组件侧（`InspectorPane`）只负责表单/下拉/文本域与本地 Edit session（自举 HSM
  `InspectorFlow`：idle / dirty / error），通过 `InspectorEvent::Op(InspectorOp)` 发出操作意图；
  Workspace 统一解析选中信息（`hsm_selection_info`）并调用 `qmodel-core::ops` 最小行编辑 + Undo 栈。
- 支持的元素与操作：
  - **state**：Name 重命名、Super state 下拉 reparent、Prologue/Entry/Exit 文本域（清空并提交即删除该块）、
    History（Add shallow/deep、切换 shallow/deep；删除走 HSM 右键 history 行）、
    Initial target/Add initial transition 下拉、Add transition（trigger + target 下拉）、Add child state、Move up/down；
    删除 state 只走 HSM 窗口右键；
  - **tran**：Trigger、Target 下拉（internal / state / state via history）、Action 同步（清空即删除）、
    Add if/Add else if/Add else（new guard）、Move up/down；删除只走 HSM 右键；
  - **choice / else**：Guard（choice）、Action（清空即删除）、Target、Add if/Add else if/Add else、Move up/down；删除只走右键；
  - **initial**：Target 下拉、Action（清空即删除）；删除只走 HSM 右键（非顶层 initial）；
  - **history**：Type（shallow/deep 按钮）、Default target 下拉、Action（清空即删除）；删除只走 HSM 右键；
  - **entry / exit**：Action code 文本域（清空即删除）；删除只走 HSM 右键；
  - **attribute / operation**：Name、Type；operation 额外提供 `Code` 文本域编辑原 `<operation><code>` 内容
    （Ctrl+Enter 提交，清空提交即删除 code 块）；attribute 保留 Move up/down、Delete attribute；
  - **statechart**：只保留 Event type（evt）一栏（Top initial target 与 Add top-level state 都在 HSM 窗口右键菜单）；
  - **class / package**：Name 重命名；其余只读提示。
- 编辑风格：Inspector 不再提供 Apply / Rename / Delete action 按钮——单行输入框按 `Enter` 提交，
  Prologue / Entry / Exit / Action / Guard 等代码文本域按 `Ctrl+Enter`（mac `Cmd+Enter`）提交；
  代码文本域清空后提交即视作删除对应块；失败保持 error 会话并显示 `ops` 错误消息、草稿保留，成功后从模型重新加载字段。
- 提交即保存：Inspector 操作 / GENERATED FILES 增删 / Undo·Redo 在成功改写模型后立即写回 `.qmodel`
  （状态栏追加 `· saved`）；写盘失败则保持 dirty 并报错，等待手动 `Ctrl+S` 重试。
  Toolbar 的 Save / Save As / `Ctrl+S` 仍保留为手动保存入口。
- 分工原则：**删除**（state/tran/choice/initial/history/entry/exit）由 HSM 窗口右键承担，Inspector 不重复删除按钮；
  其他编辑（Top initial target、Initial target、Add/Move/History/Branch、字段与代码文本域）都在 Inspector；
  attribute 不在 HSM 视图里，其 Move/Delete 保留在 Inspector。

## 文档与模型

- Open：Windows 走 Win32 原生对话框（`winfile.rs`），其他平台为路径输入对话框；
  读取文本 → `xml::parse` → `check::check`；
- New：`new_model_template` 生成 canonical 最小模型写盘并打开（默认写入 `models/`）；
- Save / Save As：真实 `std::fs::write`；Save As 后路径/标题/语言记忆同步更新；
- Undo / Redo：真实文本快照（`OpenDoc.undo_stack / redo_stack`）；
- StatusBar：操作结果、解析/检查错误（首条 error）、当前语言绑定等；
- 语言记忆：写在模型根标签 `codegen="C"` / `codegen="Rust"`（缺省按 `Rust`）；切换语言即改写并保存模型，
  下一次打开模型时从该标签恢复并同步 Toolbar Select；当前代码生成语言只保留 C / Rust（已移除 TypeScript）。
- Generate（Toolbar / `Ctrl+G`）：先提交 Inspector 未提交草稿，再按当前语言调用 `qmodel_core::codegen::generate_files`，
  以模型文件所在目录为基准解析 `<file path>`（拒绝绝对路径与反斜杠），自动建父目录，清只读→写文件→设回只读
  （Windows 下 WSL UNC 路径通过 `wsl.exe chmod` 设置/清除只读）；成功状态栏显示生成文件数，失败显示 `generate failed` 并保留 error。

## 键盘操作

- 全局（Ctrl 组合键，在输入框聚焦时也生效；对话框打开时让位给对话框）：
  `Ctrl+N` New、`Ctrl+O` Open、`Ctrl+S` Save、`Ctrl+Shift+S` Save As、`Ctrl+W` Close、
  `Ctrl+Z` Undo、`Ctrl+Shift+Z` / `Ctrl+Y` Redo、`Ctrl+G` Generate；
  其中 `Ctrl+S`（以及工具栏 Save 按钮）会先提交 Inspector 里尚未按 Enter/Ctrl+Enter 提交的字段草稿，
  再写盘保存；提交失败则停在 error 会话、不写盘。
- 保存/提交时 Inspector 只在字段值真正变化时才 `set_value`（并整批提交后再统一刷新），
  避免输入框光标/选择区和文本域滚动位置被重置跳动。
- 焦点在 Workspace（点击图表/大纲节点后自动聚焦）：
  `Esc` 清除选中、`Delete` / `Backspace` 删除选中的 GENERATED FILES 条目、
  `Enter` 打开并置顶选中项对应浮动窗口；
- 对话框：`Enter` = Confirm（Create/Open/Save/Discard），`Esc` = Cancel；
  校验失败时 Confirm 返回 false 保持对话框打开。

## UML / umodel-1（第一版）

`.umodel` 是与 `.qmodel` 正交的独立 UML 架构模型格式（`crates/umodel-core`）：

```xml
<umodel format="umodel-1">
<package name="SmHub">
    <note><![CDATA[可选补充说明，挂在任意元素下]]></note>
    <subsystem name="Core">
        <component name="DocumentStore">
            <interface name="IDocument" role="provides">
                <attribute name="path" type="String"/>
                <operation name="open" type="bool"/>
            </interface>
            <interface name="ICodec" role="requires"/>
        </component>
        <component name="Workspace">
            <interface name="IWorkspace" role="provides"/>
        </component>
    </subsystem>
</package>
<dependency from="SmHub::Core::Workspace" to="SmHub::Core::DocumentStore::IDocument" label="open/save"/>
</umodel>
```

- 元素：`package` / `subsystem` / `component` / `interface`；`note` 不是独立元素，而是任意元素下的
  `<note><![CDATA[...]]></note>` 补充说明；
- `interface` 是 component 自有接口，`role="provides"` / `role="requires"`（缺省按 provides）决定其
  显示形状：provides = 实心圆球，requires = 开口 socket；interface 可包含 `attribute` / `operation`
  （形态自由：任意属性、任意嵌套子标签、name/type 可随意书写或省略，不参与代码生成，校验只保护
  接口自身结构与引用）以及 `<note>`；
- 跨元素依赖使用统一的 `<dependency from=... to=... label=.../>`：目标必须是
  `component` / `interface` / `subsystem`，引用支持短名（唯一时）或 `A::B::C` 限定路径；
- 视图 `UmlDiagramPane` 高度借鉴 HSM 线性图渲染：画布负责层级引导线、kind 图标、元素 rail、折叠三角与选中高亮；
  dependency（实心箭头，蓝）与 realize（空心三角，紫）都作为显式的 TRANSITION 行堆叠在源元素下
  （与 HSM transition 同思路），用 lane + 箭头指向目标元素；
  接口图标按 provides（圆球）/ requires（socket）显示不同形状；左下角图例同步展示；
- Inspector 支持 umodel 元素编辑：Name、Note（清空删除 `<note>` 块）、Kind 在
  package/subsystem/component/interface 间切换（切换后自动校验结构，非法则报错不落盘）、
  interface 的 Role（provides/requires）切换；interface 的 attribute/operation 只编辑 Name/Type（签名），
  没有 Code 编辑框（member 内部形态自由，不改写/不校验）；dependency/realize 行可切换 Kind（dependency/realize）、
  编辑 Label/Note（From/To 只读）；
  各类 umodel 行（元素 / 成员 / dependency）都有 Move up/down；改名会同步更新 dependency 的引用；
- UML 视图右键菜单：元素行可 Move up/down、Delete、按 kind 新增子元素（package/subsystem/component/interface）、
  interface 可 New Attribute/New Operation、`Add Dependency` / `Add Realize` 子菜单直接指向目标
  component/interface/subsystem（realize 用于配合 required interface 的反向依赖）；已建立的
  dependency/realize 行及其箭头上右键都有 `Change Target` 子菜单，可改选它依赖的目标元素；
  member/dependency 行可 Move up/down、Delete；空白处右键可在模型根新增顶层元素；
- 单进程只打开一个模型：当前无模型时在当前进程打开，已有模型时 `Open` 通过 `spawn` 新进程传入路径打开；
  启动支持 `sm_hub <path.qmodel|path.umodel>`；umodel 下 Generate / Save As / Language 置灰；
- 示例：`models/architecture.umodel`。

## 后续路线

1. 补齐 Inspector 的其余 ops 与拖拽 retarget。
2. 接入文件监听（外部编辑自动重载）与只读生成文件确认流程。
3. InspectorFlow 完整接线（`apply_ok` / `draft_edited`）。
4. umodel 第二版：关系选中/编辑、增删元素、undo/redo、更多 UML 元素与投影。
