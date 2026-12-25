# 构建与运行

## 前置条件

- WSL 侧：`win.sh` 会查找 PowerShell 7；找不到时回退到 Windows PowerShell。
- Windows 侧：Rust/Cargo 工具链，使用 `stable-x86_64-pc-windows-msvc`（GPUI 依赖 MSVC 工具链与 Windows SDK）。
- 构建目标目录：`%TEMP%\sm_hub_build`。

## WSL 下运行

```bash
./win.sh                         # debug 运行 GUI
./win.sh release                 # release 运行 GUI
./win.sh run models/sm.qmodel    # 打开指定模型
./win.sh build [release]
./win.sh test [release]
./win.sh check -p sm_hub         # 透传 cargo 参数
```

## Windows 下运行

```powershell
.\win.ps1
.\win.ps1 release
.\win.ps1 run models\sm.qmodel
.\win.ps1 build [release]
.\win.ps1 test [release]
```

也可以使用 `win.cmd`。

## 示例模型

- `examples/ai-statechart/models/*.qmodel`：状态机示例。
- `examples/arch.umodel`：UML 架构模型示例。

## 可执行文件与 CLI

Windows 产物位于 `%TEMP%\sm_hub_build\debug\sm_hub.exe` 或 `%TEMP%\sm_hub_build\release\sm_hub.exe`。

```text
sm_hub check <MODEL>...
sm_hub generate <MODEL> [--language c|rust]
sm_hub help
```

`check` 校验一个或多个模型；`generate` 只在模型没有 validation error 时生成只读产物；`--language` 仅覆盖本次生成语言，不写回模型文件。退出码：`0` 成功，`1` 校验/生成失败，`2` 参数错误。
