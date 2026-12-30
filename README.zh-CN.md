# AgentPulse

**简体中文** · [English](README.md) · [Windows x64 预览版](https://github.com/xuexiCh/AgentPulse/releases/tag/v0.1.2) · [MIT 许可证](LICENSE)

**刚才风扇突然响了，是哪个编程助手在占 CPU？** 拖回峰值那一秒，就能看到当时的进程树、CPU 和专用工作集。AgentPulse 在 Windows 本机运行，支持识别 Codex、Claude Code、Cursor 和 OpenCode。

![AgentPulse 的模拟时间轴，选中了 CPU 峰值时的 Playwright MCP 进程](docs/agentpulse-zh.png)

*截图使用模拟数据。14:10:32 时，Playwright MCP 占整机 CPU 的 37.4%。包含它在内的 Codex 组占 42.2%，四组合计占 48.6%。*

## 一分钟上手

1. [下载便携压缩包](https://github.com/xuexiCh/AgentPulse/releases/download/v0.1.2/AgentPulse-v0.1.2-windows-x64.zip)并解压。预览版尚未签名，建议使用已更新的 Windows 11 x64。无需安装、管理员权限、账号或 API 密钥。
2. 双击 `AgentPulse.exe` 开始监控。首次采样会建立 CPU 基线。如果列表为空，可以启动一个支持的编程助手。
3. 点 CPU 卡片里的**峰值**，查看总占用最高时哪个进程最忙。悬停查看读数，拖动查看快照，滚动鼠标滚轮放大或缩小时间范围。点**返回**撤销跳转，点**返回实时**继续看当前数据。回看历史时，后台仍在采样。
4. 最小化后默认在系统托盘继续采样。单击托盘图标恢复，右键可以退出。关闭主窗口会退出程序并清空本次记录。

想先体验截图中的案例，可以在解压目录运行 `.\AgentPulse.exe --demo`。演示模式使用模拟数据，不扫描本机进程。切换演示和本机模式会重新开始记录。

## 怎么读这些数字

- **CPU** 按整机逻辑处理器总容量归一化。Agent 行是所属进程的合计，每个进程只计一次。展开后各行显示进程自身占用。搜索或筛选时，组汇总仍包含这一组的全部进程。
- **内存** 采用驻留在物理内存中的[专用工作集](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2)。`—` 表示暂时无法取得数值，`≥` 表示仅有部分数据可汇总。两次采样间启动又结束的短命进程可能被漏掉。
- **活动轨道** 在本机模式下标出每组 CPU 达到 0.05% 的时段。曲线只统计已归属的进程。可切换 1 分钟、15 分钟或 1 小时窗口，启动初期只显示已有记录。
- **MCP** 根据程序名、启动器和包名推断。能确认同一条启动链上存在重复的 npx 包装进程时，会合并服务计数。标签无法证明协议握手成功。
- **诊断** 提示先前观察到的子进程在原父进程退出至少 10 秒后仍然存活。此类进程也可能是正常后台任务。AgentPulse 只读监控，不会终止、挂起或修改被监控的进程。

识别从已知的 Windows 可执行文件名开始，沿父子关系查找后代，并用 PID 和创建时间区分进程。没有已知上级的独立脚本、远程进程以及 WSL 或容器内部的进程可能无法识别。同名程序、权限不足或父进程过早退出都可能影响归属判断。

## 快捷键和隐私

| 操作 | 功能 |
| --- | --- |
| Ctrl K 或 Ctrl F | 搜索进程名、PID 或项目标签，支持 Ctrl V 粘贴 |
| ↑ / ↓ / Enter | 选择匹配项并在进程树中定位，也可用 Enter 展开或收起分组 |
| Esc | 关闭菜单、清空搜索或返回跳转前的位置 |
| Ctrl P / P | 定位总 CPU 峰值 / 选中行的峰值。也可点击进程行的趋势图 |
| Ctrl C | 在搜索框外复制选中进程的 PID，也可点击详情中的 PID 行 |
| 空格 / ← / → | 暂停查看或返回实时 / 前后移动一个采样点 |
| Home / End | 显示范围起点 / 返回实时 |
| Ctrl T / Ctrl L | 用鼠标或方向键预览主题，点击或按 Enter 应用 / 切换中英文 |
| Ctrl D / F1 | 切换演示数据 / 操作提示 |

应用没有遥测或云端服务。历史记录只保存在内存里。默认会读取本机进程列表，并通过 Windows 管理规范服务（WMI）查询新发现的 Agent 和相关解释器候选进程的命令行。提取标签后丢弃原始参数。项目标签取自受支持的工作目录参数的最后一级目录名。**分享本机截图前请检查其中的项目名等信息。**

使用 `--no-labels` 启动可在本次运行中禁用 WMI 命令行查询，也可以在设置里关闭标签识别。关闭后 MCP 和项目识别能力会降低。`--tray` 直接启动到托盘，`--lang zh` 或 `--lang en` 指定界面语言。默认使用 Direct2D 软件绘制。传入 `--gpu` 可让 Windows 选择加速渲染，失败时回退到软件绘制。

启动失败、绘图重试后仍然失败或发生 Rust panic 时，程序会尝试在 `%LOCALAPPDATA%\AgentPulse\last-failure.txt` 留下简短记录。内容仅包括版本、时间和 Windows 错误码或可用的源码文件名及行号。只保留最近一次，不上传。进程被外部终止时可能没有记录。

## 自定义主题

按 **Ctrl T** 选择青柠夜色、深海蓝或云雾白。也可以把 [lime.json](themes/lime.json) 复制到 `%LOCALAPPDATA%\AgentPulse\themes\`，换一个文件名，修改 `id`、`zh`、`en` 和 `#RRGGBB` 颜色后重启。`palette` 的四个颜色按顺序对应 Codex、Claude Code、Cursor、OpenCode。

主题格式版本为 1，最多加载 5 个自定义 UTF-8 JSON 文件，每个不超过 16 KiB。ID 需唯一，可包含 1 至 36 个英文字母、数字、下划线或连字符。格式有误、颜色对比度过低的主题会被跳过。具体规则见[主题校验代码](src/theme.rs)。修改过的偏好保存在 `%LOCALAPPDATA%\AgentPulse\settings.json`。

## 构建和验证

开发环境使用 Rust 稳定版及 x64 MSVC 工具链、Visual Studio C++ Build Tools、Windows SDK 和 PowerShell 7。打包脚本还会从 `rust-docs` 组件读取标准库版权声明。

```powershell
cargo run --locked -- --demo
cargo test --locked --all-features
cargo clippy --locked --all-features --all-targets -- -D warnings
cargo run --locked --features capture -- --render-demo
.\tools\portable.ps1
```

可选的 `capture` 功能会从模拟数据生成 PNG，保存在 `target/screens`。有系统托盘和本机 WMI 服务的桌面环境可运行 `cargo test --locked --all-features -- --ignored` 检查系统集成。`cargo run --release --locked --features capture -- --verify --demo` 会在隐藏原生窗口中测试交互。去掉 `--demo` 可短测本机采样和绘制，汇总结果保存在 `target/verify-live.txt`。隐藏窗口绘制耗时不能直接换算成实际屏幕帧率。

[采样线程](src/worker.rs)约每秒采样一次，最多保留 4 帧待处理数据。[历史缓冲区](src/history.rs)保留最近一小时的分组汇总，进程明细预算约 16 MiB，超出时先舍弃较早的明细。[原生绘制层](src/surface.rs)按需绘制，隐藏时释放绘图缓存。应用无需捆绑浏览器运行时。

[反馈问题](https://github.com/xuexiCh/AgentPulse/issues)时请附 Windows 版本、显示缩放比例、复现步骤和期望结果。优先使用演示截图，避免上传真实命令行、路径、提示词或凭据。
