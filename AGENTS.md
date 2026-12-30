# TerraTerm 开发指引

TerraTerm 是会话客户端，不是 Shell 宿主。关窗后接回的是原进程，不是把命令重新跑一遍。优先保持这一行为，再考虑性能和代码组织。

- **Windows Desktop**：仓库根目录的 Rust 包，`src/main.rs` 解析 `Launch` / `Options`，`src/lib.rs` 组织模块，`src/ui/app.rs` 的 `run` 启动 CPUI。使用说明：[中文](docs/desktop.zh-CN.md) / [English](docs/desktop.md)。
- **ReConsole**：独立仓库。先看 `Cargo.toml` 的实际依赖；当前开发布局是相邻的 `../console_test`。宿主、管理器、Bridge、SDK 和协议不在本仓库实现。不要把其他仓库的未提交改动当作本项目的一部分。
- **Android**：`android/app` 是 Kotlin / Compose 应用，`android/reconsole-client` 是独立的 JVM 协议客户端，不经 Rust FFI。构建和测试见 [Android 指南](docs/ANDROID_CN.md)。改协议前核对两端的协商、降级和测试。
- [PLAN.md](PLAN.md) 记录设计方向和验收条件，不是已交付功能清单。面向用户的行为变化同步更新中英文指南。版本、依赖和发布参数以清单、锁文件与 `.github/workflows/` 为准。

## Desktop：按改动找入口

| 改什么 | 从哪里读 | 边界 |
| --- | --- | --- |
| 窗口、标签、快捷键 | `src/ui/app.rs`、`src/ui/app/`、`src/ui/action.rs`、`src/keymap.rs` | `TerraTerm` 管多个 `Workspace`，每个窗口持有 `Tab` 和 `Pane`。菜单、侧栏、快捷键共用操作分发。跨窗口移动的是活的 Pane，不重连。 |
| 本机会话、发现、启动历史 | `src/workspace.rs`、`src/ui/app/startup.rs`、`src/profiles/`、`src/recent.rs` | 每窗口一个 registry worker，`Job` → `Event` → `Workspace::receive`。恢复只等本批书签；默认或命名 Shell 等待后台发现。历史在 ReConsole，Explorer Jump List 只是投影。 |
| 连接与权限 | `src/ui/session.rs`、`src/ui/app/access.rs`、`src/shared.rs`、`src/ssh/client.rs`、`src/remote/` | 先区分控制者、旁观者和直接 SSH。Remote 的登录池按身份及跳板链复用；关闭通道不得打断同一登录的其他通道。 |
| 终端 I/O 与调度 | `src/terminal/hosted.rs`、`src/terminal/outbound.rs`、`src/ui/app/schedule.rs` | 本地读线程与共享写线程池分离；每个 View 的写入有序，只有相邻的尺寸请求可以合并。关闭最后窗口时异步等已接收的写入结束。前台先更新，后台轮转；预算用尽要再次唤醒，包括最小化时。 |
| 终端数据与绘制 | `src/terminal.rs`、`src/pages.rs`、`src/scrollback.rs`、`src/ui/pane/`、`src/text.rs` | `Screen` 驱动 Winc，`Pane` 处理输入、IME 和 CPUI 绘制。仅未分页的稳定主屏历史可跨帧复用搜索结果；重新编号、历史回退或重排必须失效。 |
| 设置与系统集成 | `src/settings.rs`、`src/ui/settings/`、`src/service.rs`、`src/update/`、`src/diagnostics/` | `%LOCALAPPDATA%\TerraTerm` 下偏好跨进程共享；布局按实例和窗口槽位租用；共享 Shell / 串口模板由 ReConsole 管理。新界面文字同时维护 `src/i18n/zh_cn.rs`。 |

## 不要破坏的约束

1. **恢复、分离与终止**：`Join` / `Claim` 只接入已有会话，检查状态、名称、PID，恢复书签还要核对可用的会话 ID。不要根据显示标题定位进程，不抢占，不把接入失败降级成重跑命令。`Replay` / `Duplicate` 才是新启动。区分常驻偏好与当前控制权。
2. **三条连接路径**：本地 Shell、串口和本机 OpenSSH 走 `Hosted`；内建直连 `russh` 走 `Ssh`，不能分离；本地只读及远程 ReConsole 走 `Shared`。旁观者只看快照，不应写输入、回复 VT 查询或改变对方尺寸。Remote 在 SSH 上协商 ReConsole v2；不能绕开握手、主机身份检查或自动重放操作。
3. **响应性与顺序**：Winc 模拟器不是 `Send`。保持 UI 线程上的解析和增量绘制，慢 I/O 放在后台。使用有界队列、缓冲复用和事件唤醒；区分暂时背压与断开。不得截断粘贴、乱序或丢弃原始 VT。后台标签和最小化窗口仍须消费输出并处理终端问答。
4. **历史与渲染**：分页连接以宿主为历史来源；未分页连接才用本地回滚。不要把历史重新喂给模拟器，避免在任意读取边界发布半帧。保持提交边界、同步输出超时、历史代次、绝对行号和视口锚点一致。搜索和复制不跨未加载的缺口。保留行级失效和损伤裁剪。
5. **状态与隐私**：`--new` 等显式启动不能覆盖待恢复的标签。新加本地偏好时同时维护 `Settings::merge` 和旧快照合并测试；锁内重读，只有明确编辑的字段覆盖磁盘值。终端标题、目录和活动仅作提示；不把远端路径当本机文件打开。日志只记事件、错误类型与汇总指标，不记终端内容、路径、主机、按键或凭据。

**Remote 的压缩策略由 TerraTerm 客户端决定。** Desktop 和 Android 的标准实现只请求 ReConsole 的应用层 Zstd，不主动开启 SSH zlib，也不为压缩重新登录。`Auto` 以目的端 SSH 实际协商的下行算法为准，避免重复压缩。ReConsole 不感知 SSH 压缩，第三方客户端可以只用 SSH zlib，也可以不压缩。

按主机和服务保存偏好，每条 SSH 通道重新协商。桌面端入口 `src/remote/bridge.rs`、`src/remote/download.rs`；Android 入口 `ReConsole.kt`、`TerminalWire.kt`。`hello` 宣告支持不是选择压缩，两个独立能力不能相互推断：

- `zstd`：仅 `attach_for` 主动选择并收到明文确认后，持续解压终端下行到 EOF，原 VT / 视图记录解析器不变。
- `zstd_frames`：仅大数据操作显式带 `accept_zstd:true` 时允许带标记的独立压缩帧。长度、解压上限、校验和、帧结束都要验证，不能预读下一帧。订阅 ACK、心跳、主机状态和控制请求不使用压缩帧。缺少此能力不阻止连接。改动同步更新相邻 SDK、双端测试和协议说明。

## 本地验证

在 Windows x64、稳定版 Rust MSVC 和 Visual Studio C++ 工具环境下，从仓库根目录运行。先按 [构建说明](docs/desktop.zh-CN.md#构建与打包) 准备匹配的 SDK。不要用系统同名 `OpenConsole.exe` 替代持久宿主。

- 日常优先跑改动模块及调用方，例如 `cargo test --locked --lib settings::tests`、`cargo test --locked --lib remote::tests`、`cargo test --locked --lib ui::pane::`。CLI 解析用 `cargo test --locked --bin terraterm`。提审前参考 `.github/workflows/windows.yml` 的 `cargo fmt --check` 和 `cargo test --release --locked --lib --bin terraterm`。
- 终端输入与绘制优先复用 `cpui::Context` / `Offscreen` 测试。真实宿主用绝对路径设置 `RECONSOLE_TEST_HOST`，再运行 `cargo test --locked --lib -- --ignored live_group_tear_off_and_merge_keep_each_seat_and_order accepted_input_and_resize_reach_the_same_process_after_immediate_detach`。仅按需选取忽略项；有的会操作 Explorer 或下载发布资产。
- 性能：`cargo build --locked --release --features perf-counters --bin terraterm`。在隔离实例比较相同负载，区分收发、解析、布局和实际绘制；`wheel_to_output_proxy` 不是输入到显示的延迟。真实窗口检查见指南的「发布前终端测试」。`--instance` 隔离会话命名空间，不隔离共享偏好；自动化测试使用临时数据目录。
- 弱网基线：`cargo run --locked --release --example terminal-link` 输出应用层 JSONL；加 `-- --ssh` 在两个隔离的 russh 端点间重放同一份数据，比较原流、SSH `zlib@openssh.com`、应用层 Zstd-1。`cargo test --locked --example terminal-link` 验证边界。两种模式都接受 `--bridge-stdin`：带长度前缀的未压缩 `attach_for` 应答及有限输出，不含 hello，至多 16 MiB、65,536 次读取。仅用受控测试数据，不记录原始终端内容。
- 真实宿主：构建示例后运行 `bun tools/terminal/link/live.js PATH/TO/reconsole.exe target/release/examples/terminal-link.exe`。使用配有匹配 `OpenConsole.exe` 的可信安装。独立实例中分别采集 AI 文本分片回放、TODO/PLAN 重绘、`cmd.exe`，每组只采一次，三条路径各比较逐读 flush 和至多 8 ms 的无损合并。SSH 下行计入数据包填充与认证标签，不含握手、通道开关和 TCP/IP。每次 flush 后逐字节校验。`same_history_with_vt` 表示历史标记重复但仍有 VT，不能按此跳帧。
- `codec_timings` 是编解码纳秒，`local_delivery_us` 是内存 SSH 端到端校验微秒。`model[].read_age_us` 是**模拟**的读取到所在批次完全送达的时间，使用对应层的字节数，含合并等待、限速排队和单向传播，不含 CPU、TCP/IP、绘制或 EOF。`peak_unacked_bytes` 假设整批送达后立刻确认，不代表已有画面 ACK。实验不改变正式协议。
- 分发：`tools/package.sh` 要求可信的宿主 ZIP 与校验值；配套管理器和启动器从匹配的 SDK 源码构建。不要手改 `target/` 中的产物来修复源码问题。
