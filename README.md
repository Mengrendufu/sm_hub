# smodel (sm_hub)

面向人工智能时代的线性状态机/UML建模工具。

```
                   render |------------|
                     <--  | .qmodel    | modify
    human --> sm_hub      |            |  <--   AI Agent
                     -->  | .umodel    |
                    edit  |------------|
```

`.qmodel`: 状态机；
`.umodel`: UML架构图；

## 状态机拓扑

状态机语义遵循 [Practical UML Statecharts in C/C++, 2nd Ed](https://www.state-machine.com/psicc2/)：支持层级状态、入口/出口动作、初始与历史状态、转换以及 choice/else 条件分支；

## UML元素

支持 `Package`、`Subsystem`、`Component`、`Interface`（`role` 为 `provides` / `requires`）四种建模元素以及元素间的 `dependency` 和 `realize` 关系。

完整说明见 [模型文件文档](docs/models.md)。


## Code generation

`.qmodel` 经校验后按 `<file>` 模板生成只读 C/Rust 源码；`.umodel` 只描述结构与关系，不生成代码。

完整说明见 [代码生成文档](docs/code-generation.md)。

## Build & Commands

Windows/WSL 构建、运行、测试和 CLI 用法见 [构建与运行文档](docs/bring-up.md)。

## Usage

GUI 操作、编辑与快捷键、诊断、外部文件同步见 [使用说明](docs/usage.md)。

## Reference

[Linear Statechart Notation](https://www.state-machine.com/ai-statechart)
