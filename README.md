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

## Code generation

`.qmodel` 校验后按模型里的 `<file path>` 模板生成只读源码，支持 C 和 Rust 两种目标；生成文件只读，改了模型重新生成。`.umodel` 只描述结构与关系，不生成代码。

### C

[sm_hsm](https://github.com/Mengrendufu/sm_hsm)

### Rust

[rs_hsm_](https://github.com/Mengrendufu/rs_hsm_)

## UML元素

支持 `Package`、`Subsystem`、`Component`、`Interface`（`role` 为 `provides` / `requires`）四种建模元素以及元素间的 `dependency` 和 `realize` 关系。

## Usage

WSL 下经 Windows 工具链构建和运行（产物在 `%TEMP%\sm_hub_build`）：

```bash
./win.sh                 # debug 运行 GUI
./win.sh release         # release 运行 GUI
./win.sh build [release]
./win.sh test [release]
```

Windows 侧使用 `.\win.ps1 ...` 或 `win.cmd ...`。

无界面 CLI：

```bash
sm_hub check models/arch.umodel models/sm.qmodel
sm_hub generate models/sm.qmodel --language rust
sm_hub help
```

## Reference

[Linear Statechart Notation](https://www.state-machine.com/ai-statechart)
