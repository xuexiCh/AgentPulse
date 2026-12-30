# AgentPulse

[简体中文](README.zh-CN.md) · **English** · [Windows x64 preview](https://github.com/xuexiCh/AgentPulse/releases/tag/v0.1.2) · [MIT](LICENSE)

**Which coding agent made your laptop fan spin up?** Drag back to the spike and see the process tree, CPU use and private working set at that second. AgentPulse runs locally on Windows and recognizes Codex, Claude Code, Cursor and OpenCode.

![AgentPulse showing a simulated CPU spike and the Playwright MCP process behind it](docs/agentpulse.png)

*Simulated data. At 14:10:32, Playwright MCP used 37.4% of machine CPU. Its Codex group used 42.2% including that process. All four groups together used 48.6%.*

## Try it in a minute

1. [Download the portable ZIP](https://github.com/xuexiCh/AgentPulse/releases/download/v0.1.2/AgentPulse-v0.1.2-windows-x64.zip) and extract it. The preview is unsigned. Use an up-to-date x64 Windows 11 installation. No installer, account, administrator rights or API key is required.
2. Open `AgentPulse.exe` to start monitoring. The first reading establishes a CPU baseline. Open a supported agent if the list is empty.
3. Click **Peak** on the CPU card to see the busiest process when total agent CPU peaked. Hover over the chart for a reading, drag to inspect a snapshot, or use the wheel to zoom around the pointer. Click **Back** to undo a jump or **Go live** to resume the live view. Sampling continues during review.
4. Minimize to keep collecting in the notification area. Click the tray icon to restore, or right-click to quit. Closing the window exits the app and clears its history.

To explore the sample incident without reading running processes, use `.\AgentPulse.exe --demo`. The header and footer mark simulated data. Changing between demo and live starts a fresh timeline.

## What the numbers mean

- **CPU** is a process's share of total logical CPU capacity between samples. Group rows include all attributed processes once. Child rows show individual usage. Searching and filtering leave group totals intact.
- **Memory** is resident [private working set](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2). `—` means unavailable. `≥` marks an incomplete total. A process that starts and exits between samples can be missed.
- **Activity** in live mode marks intervals with at least 0.05% CPU for that agent. The chart covers attributed processes only. The time axis grows until it reaches the chosen 1-minute, 15-minute or 1-hour window.
- **MCP** is a process label inferred from known executable, launcher or package names. Matching npx wrappers are folded into the server count when possible. A label cannot establish that an MCP handshake succeeded.
- **Diagnostics** flags a previously observed child whose parent has been gone for at least 10 seconds. A detached process may be intentional. AgentPulse never terminates, suspends or changes a monitored process.

Detection starts from recognized executable names and follows local Windows descendants. A PID is paired with its creation time. Standalone script launchers without a recognized ancestor, remote processes, and processes inside WSL or containers may be absent. Shared executable names and inaccessible parents can lead to misclassification.

## Controls and privacy

| Control | Action |
| --- | --- |
| Ctrl K or Ctrl F | Search by name, PID or project label. Paste a PID with Ctrl V. |
| ↑ / ↓ / Enter | Choose a match and reveal it in the process tree. Enter also toggles a selected branch. |
| Esc | Close a menu, clear a search or return to the view before a jump |
| Ctrl P / P | Find the overall CPU peak or the peak for the selected row. Clicking a row's trend also finds its peak. |
| Ctrl C | Copy the selected process ID outside the search box. You can also click its PID in Details. |
| Space / ← / → | Pause the view or go live / move by one sample |
| Home / End | Start of the visible range / live |
| Ctrl T / Ctrl L | Preview themes with the mouse or arrow keys, then click or press Enter to apply / switch languages |
| Ctrl D / F1 | Toggle demo data / keyboard help |

The app has no telemetry or cloud service. Process history stays in memory. By default it reads the local process list and asks Windows Management Instrumentation (WMI) for command lines of newly seen agent and interpreter candidates. It discards raw arguments after classification. A project label is the final folder component of a supported working-directory argument. **Treat live screenshots as private.**

Start with `--no-labels` to skip WMI command-line reads for the entire run, or disable label detection in Settings. This reduces MCP and project identification. `--tray` starts minimized. `--lang en` and `--lang zh` set the UI language. Software Direct2D is the default. `--gpu` lets Windows choose an accelerated target with a software fallback.

If startup fails, drawing fails after retries, or a Rust panic occurs, AgentPulse tries to save a short report to `%LOCALAPPDATA%\AgentPulse\last-failure.txt`. It contains the version, time and a Windows error code or a source filename and line when available. It replaces the previous report and stays on your PC. An external termination may leave no report.

## Themes

Choose Night Lime, Deep Ocean or Cloud White with **Ctrl T**. To add a custom theme, copy [lime.json](themes/lime.json) into `%LOCALAPPDATA%\AgentPulse\themes\` under a new filename. Change `id`, `en` and `zh`, edit the `#RRGGBB` colors, and restart. The four palette entries map to Codex, Claude Code, Cursor and OpenCode in that order.

Version 1 accepts up to five additional UTF-8 JSON files of at most 16 KiB each. IDs must be unique and contain 1–36 ASCII letters, digits, underscores or hyphens. Invalid or low-contrast themes are skipped. See the [theme checks](src/theme.rs). Preferences are saved to `%LOCALAPPDATA%\AgentPulse\settings.json` when changed.

## Build and check

Use stable Rust with the x64 MSVC toolchain, Visual Studio C++ Build Tools, a Windows SDK, and PowerShell 7. The portable packaging script also uses Rust's standard library notices from the `rust-docs` component.

```powershell
cargo run --locked -- --demo
cargo test --locked --all-features
cargo clippy --locked --all-features --all-targets -- -D warnings
cargo run --locked --features capture -- --render-demo
.\tools\portable.ps1
```

The optional `capture` feature renders synthetic PNGs under `target/screens`. On a desktop with a tray and local WMI, run `cargo test --locked --all-features -- --ignored` for the opt-in OS checks. `cargo run --release --locked --features capture -- --verify --demo` exercises a hidden native window. Omit `--demo` for a short local sampling benchmark. Its aggregate report lives in `target/verify-live.txt`. Hidden draw timings do not measure display refresh rate.

The [worker](src/worker.rs) samples roughly once per second and queues at most four pending frames. The [history buffer](src/history.rs) keeps up to one hour of group totals and budgets about 16 MiB for PID detail. Older detail expires first. The [native renderer](src/surface.rs) paints on demand and drops graphics caches when hidden. There is no bundled browser runtime.

[Report an issue](https://github.com/xuexiCh/AgentPulse/issues) with the Windows version, display scaling, steps and expected result. Prefer a demo screenshot. Please omit real command lines, paths, prompts and credentials.
