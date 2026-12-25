# 代码生成

`.qmodel` 校验后按模型里的 `<file path>` 模板生成只读 C/Rust 源码；`.umodel` 只描述结构与关系，不生成代码。

## 模板与指令

模板使用 `$directive${<package>::<Object>}` 形式：

- `::` 用于嵌套 package，按完整包路径定位 class、package attribute 或 package operation。
- package 本身不能直接作为 `$declare` / `$define` 的对象引用；必须写完整成员路径。
- 同一 package 下 attribute / operation / class 的叶子名称必须唯一，否则引用会产生歧义。
- `<file path>` 必须是相对模型目录的路径，不允许绝对路径或反斜杠。
- 生成文件写入后为只读；生成块前后会带 `// vvv...` / `// ^^^...` 包围注释，便于在产物中定位原语块。
- 非空输出指令才产生包围注释；空输出指令不会产生注释块。

## 原语

| 原语 | C | Rust |
|---|---|---|
| `$declare_ao${Pkg::Class}` | 按模型顺序生成 struct 及 class operation 原型 | 生成 struct、attribute 字段与 history 字段 |
| `$define_ao${Pkg::Class}` | 生成 class operation 定义，使用 `<code>` | 生成 `impl Class` 及 operation 方法，使用 `<code>` |
| `$declare_sm${Pkg::Class}` | 生成 statechart 前向声明，要求 class 有 statechart | 空输出 |
| `$define_sm${Pkg::Class}` | 生成完整 statechart 实现，要求 class 有 statechart | 生成 `impl HsmTrait for Class` 及状态机实现 |
| `$declare${Pkg::Class}` | 等价于 `$declare_ao` + `$declare_sm` | 等价于 `$declare_ao` |
| `$define${Pkg::Class}` | 等价于 `$define_ao` + `$define_sm` | 等价于 `$define_ao` + `$define_sm` |
| `$declare${Pkg::Attribute}` | 公开属性 `extern` 声明，私有属性 `static` 声明 | 空输出 |
| `$define${Pkg::Attribute}` | 生成属性定义，`<code>` 作为初始化表达式 | 生成 `pub`/私有属性定义，要求 `type` 与非空 `<code>` |
| `$declare${Pkg::Operation}` | 公开函数外部原型，私有函数 `static` 原型 | 空输出 |
| `$define${Pkg::Operation}` | 生成函数定义，使用 `<param>` 与 `<code>` | 生成函数定义，使用 `<param>` 与 `<code>` |

`$declare${...}` / `$define${...}` 按对象类型分派：class 走 AO + SM；package attribute / operation 必须写完整成员路径。`$declare_ao`、`$define_ao`、`$declare_sm`、`$define_sm` 只接受 class；`$declare_sm` / `$define_sm` 只生成 statechart 部分，不输出 class operation。需要 class operation 定义时，模板中必须包含 `$define_ao`。

所有原语都可用于模板，只是拆分粒度不同：`$declare${...}` / `$define${...}` 用一条原语完成组合声明或定义，`$declare_ao`、`$define_ao`、`$declare_sm`、`$define_sm` 可分别控制 AO（结构体 + operation）和状态机的生成位置。

## visibility 与 modifiers

`visibility` 控制访问/链接性，`modifiers` 控制只读、可变、内联等声明行为；两者正交。私有统一用 `visibility="private"`，不要把 `static` 当作 modifier。

### C

| 元素 | visibility | 支持的 modifiers | 生成效果 |
|---|---|---|---|
| `class` | `public`（缺省）/ `private` | 不支持 | C 没有类型访问控制，visibility 不改变语法 |
| class `attribute` | `public`（缺省）/ `private` | 不支持 | 结构体字段，visibility 不改变语法 |
| class `operation` | `public`（缺省）/ `private` | `const`、`inline` | `public` 外部函数，`private` 加 `static`；`const` 将隐式首参改为 `Class const * const me`，否则 `Class * const me`；`inline` 加 `inline` |
| package `attribute` | `public`（缺省）/ `private` | `const`、`mut` | `public` 声明 `extern`、定义普通变量，`private` 加 `static`；`const` 加 `const`；`mut` 无额外关键字；`<code>` 作为初始化表达式 |
| package `operation` | `public`（缺省）/ `private` | `inline` | `public` 外部函数，`private` 加 `static`；`inline` 加 `inline`；`const` 不支持 |

- C 的 `visibility` 只影响自由函数/自由变量（`static` 与外部链接），不改变 class 或 class attribute。
- class operation 的显式参数只来自 `<param>`，`const` 只改变生成器插入的隐式 receiver 类型。

### Rust

| 元素 | visibility | 支持的 modifiers | 生成效果 |
|---|---|---|---|
| `class` | `public`（缺省）/ `private` | 不支持 | `pub struct` / `struct` |
| class `attribute` | `public`（缺省）/ `private` | 不支持 | `pub field: T` / `field: T` |
| class `operation` | `public`（缺省）/ `private` | `const`、`inline` | `pub fn` / `fn`；`const` 将 receiver 改为 `me: &Class`，否则 `me: &mut Class`（不是 `const fn`）；`inline` 加 `#[inline]` |
| package `attribute` | `public`（缺省）/ `private` | `const`、`mut` | `pub` / 私有；`const` → `const`，`mut` → `static mut`，否则 `static`；必须有 `type` 与非空 `<code>` |
| package `operation` | `public`（缺省）/ `private` | `const`、`inline` | `pub fn` / `fn`；`const` → `const fn`；`inline` 加 `#[inline]`；`mut` 不支持 |

- Rust 的 `visibility` 控制 `pub`；class operation 的显式参数只来自 `<param>`，`const` 只改变隐式 receiver 类型。
- `const` 与 `mut` 冲突，`mut` 仅用于 package attribute；class 和 class attribute 不接受 `modifiers`；未知、冲突或不适用于当前元素的 modifier 在代码生成时报错。

## Examples

- C：[sm_hsm](https://github.com/Mengrendufu/sm_hsm)
- Rust：[rs_hsm_](https://github.com/Mengrendufu/rs_hsm_)
