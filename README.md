# HearthLens（炉镜） — 炉石传说轻量化记牌器

**HearthLens（炉镜）** 是一款基于 **Tauri v2 + Rust + React 19** 构建的 Windows 平台《炉石传说》桌面记牌器。项目坚持 **100% 纯官方日志解析**（`Power.log` / `Decks.log` / `LoadingScreen.log`），**不读取游戏内存、不注入游戏进程、不修改客户端文件**，兼具低资源占用与现代极简界面体验。

---

## 核心功能

### 1. 实时透明浮窗与智能显隐
- **双向卡牌追踪**：右侧追踪我方剩余牌库、手牌与已打出（含衍生牌）；左侧追踪对手职业、手牌来源（起手留牌 / 抽牌 / 衍生 / 回手 / 复制 / 硬币）、费用与 Buff 变化、**对手已知牌库（对局开始时效果牌等）**及已打出卡牌，支持一键复制对手战网 ID。
- **坟场与牌库秩序联动**：内置坟场标签页（阵亡随从 / 已施放法术 / 弃牌 / 爆牌四分类）；探底置顶及「波涛形塑」等置底卡牌直接融入主牌库列表并精确扣减随机区张数；支持牛头人酋长/奇利亚斯备牌分组与宇宙卡组重复牌预警。
- **回溯追踪**：识别出牌撤销，按回溯后的完整日志恢复手牌来源与入手回合，撤销该次出牌和衍生牌记录。
- **实时场攻计算器**：独立敌我场攻浮窗，准确区分休眠、冻结、突袭/冲锋、风怒、发射台与本回合可攻击状态；当前行动方回合排除睡眠随从并随每次攻击动态更新。
- **实时任意位置拖拽与浮窗方案**：默认可直接按住任意浮窗区域（拖动超 `3px` 触发）实时调整位置，松手自动保存并交还焦点给炉石；在「系统设置 → 透明浮窗与性能监测」中支持开启**锁定浮窗位置**恢复完全鼠标穿透，也可保存、应用、覆盖或删除多套命名浮窗方案。
- **场景自适应与防遮挡**：自动跟随炉石窗口位置并仅在对局场景显示，切出游戏自动隐藏；仅在游戏运行时允许进入全屏布局编辑模式，解锁后自动切至游戏画面避免其他窗口遮挡。

### 2. 起手留牌建议（HSGuru / 驴子网联动）
- **对局内 0ms 留牌浮窗**：进入换牌（`MULLIGAN`）阶段自动弹出紧凑型留牌建议浮窗，直接读取本地 SQLite 已缓存的留牌数据，清晰展示每张候选手牌的**起手胜率影响**与**主动留牌影响**（含样本局数），我方确认换牌后立即收起。
- **智能卡组匹配与实时切段位**：支持持久化环境卡组缓存与本地自动匹配卡组 ID / 原型，单构筑样本不足时智能回退原型或全职业数据；仅在**留牌浮窗**内随时切换 7 个天梯分段（前 1000 / 前 5000 / 传说 / 钻 4–1 / 钻 5–传说 / 青铜–白金 / 全分段）。内嵌浏览器已移除，本地 SQLite 已缓存留牌数据仍可 0ms 读取与展示，云端留牌同步接入中并温和降级。

### 3. 回合计时与标准机制计数器
- **动态回合倒计时**：独立区分换牌阶段与正式对局各回合时长，临近烧绳自动高亮提醒。
- **竖向双列机制计数器（41 项，独立开关）**（整合于回合计时浮窗下方，我方/敌方分列排布，悬停查看详情；计数器区域支持限高滚动，兼容锁定穿透滚轮与防双轮）：
  - **独立自定义开关**：系统设置内置紧凑「管理单项」弹窗（不拉长设置页），支持搜索、6 大分类筛选、全部开启/全部关闭，切换后局内浮窗 0ms 即时过滤。
  - **古神恩佐斯**：追踪「恩佐斯，梦境之末」及相关古神体系的进度与效果计数。
  - **死亡骑士体系**：覆盖死骑核心机制（符文、尸体、亡语等）动态对局计数。
  - **通用机制与奇闻/光环**：克苏恩 4 项技能（愤怒 / 领域 / 凝视 / 仆从，兼容本体技能使用标签）、兆示（含双倍/三倍战吼递进）、死亡之翼减费实时 `COST` 校准、灌注、延系提醒、亚煞极随从法力（仅牌库含亚煞极时显示）、疲劳伤害提示，以及奇闻/光环等通用效果计数。
  - **2025 迅猛龙年 / 2026 圣甲虫年**：补齐两个标准年度的新卡与机制动态计数器，支持延迟弃牌回滚与「回溯」快照完整还原。

### 4. 奥秘推测与悬停发现池预览
- **奥秘排除引擎**：根据对局内攻击、施法、打出随从及特定随从限制（如「火光之龙菲莱克」仅释放火焰法术）实时排除不可能触发的奥秘候选，支持标准/狂野卡池自动识别、狂野重印奥秘去重及限高滚轮下拉。
- **出牌前发现池悬停预览**：出牌前悬停我方手牌/牌库中的发现牌，或悬停对手「发现衍生」未知手牌时，自动展开当前职业与模式下的完整候选卡池与命中率估算，同时预览衍生关联牌。

### 5. GPU 零拷贝纯净录屏与帧率监测
- **纯净游戏画面录制**：基于 Windows Graphics Capture（WGC）+ **D3D11/DXGI GPU 零拷贝硬件编码** + 进程独占音频（WASAPI Process Loopback），大幅降低 CPU 占用，录制画面**不包含记牌器浮窗**；默认关闭，首次启动弹窗引导并提示 GPU/磁盘占用。
- **H.264 / HEVC 双编码与时间轴回放**：支持极高画质、原生分辨率 60fps、1080p 60fps 三档画质与 **H.264 / HEVC (H.265)** 编码器切换；对局内自动打点记录回合与断线重连节点，支持在「战绩统计 / 录像管理」中配合时间轴跳转回放、收藏锁定与 FFmpeg 二次压缩。
- **实时帧率浮窗**：实时监测游戏帧率、1% Low 帧与编码帧率，支持常驻显示。

### 6. 战绩统计、卡组库与环境卡组
- **多维度战绩复盘与录像管理**：支持后端全量条件筛选与分页浏览，按标准 / 狂野 / 休闲模式统计总胜率、先后手胜率、各卡组与各职业对阵胜率、每日趋势日报与连续上分统计，并提供独立录像管理入口；顶栏整合为单行左右平衡布局。
- **对阵分析**：从卡组库点击「对阵分析」，或在战绩总览中点击卡组、对手职业，进入对局记录。可组合模式、日期、卡组、先后手、结果与对手职业筛选。胜率按筛选后的全部页计算，平局计入总局数。职业按钮展示其他条件相同时各职业的表现。
- **卡组整理**：按名称、职业或代码搜索，按模式过滤，收藏常用套牌，并可按名称或对局数排序。删除卡组需二次确认，历史对局保留并归入未绑定分组。
- **卡组库体验优化**：固定顶部导入区与右侧详情面板，仅左侧卡组列表独立滚动；套牌详情支持悬停预览卡牌立绘与效果、代码旁一键复制、对局中锁定防误切追踪卡组，以及后台静默识别剪贴板卡组代码（不打断当前页面）。
- **纯 HTTP 云端环境卡组（HSGuru / 驴子网）**：直接对接 HearthLens-Data（Cloudflare Worker + KV）只读 JSON 接口，**0 内嵌 WebView2 子进程、0 广告子帧**；默认直连 HearthLens-Data 正式云端服务（开发调试可通过 `HEARTHLENS_META_API_URL` 环境变量覆盖），提供标准 / 狂野 × 全分段 / 钻五至传说 / 传说前 1000 × 近 24 小时 / 当前补丁共 12 组 Top 40 卡组榜、逻辑日 + `ETag / 304` 同日实时条件刷新、云端人工译名词典按需缓存与离线本地回退；本地解码补全中文卡组名、费用曲线与备牌，支持热门原型自动换行快捷筛选、跨分片保留筛选条件、一键重置与一键复制代码；页面采用独立双列瀑布流、无顶部彩条，异常提示零域名泄露。

### 7. 全量卡牌图鉴与战网账号快速切换
- **卡牌图鉴（2026 圣甲虫年标准轮换）**：独立侧边栏页面支持标准 / 狂野切换（狂野保留重印版本）与「包含衍生 / 不可收集牌」开关，右上角提供「同步最新卡牌」按钮一键刷新；提供空格多词模糊搜索、常驻职业与法力多选、可折叠多维筛选（扩展包 / 稀有度 / 类型 / 种族 / 派系 / 关键字 / 死骑符文 / 攻血范围）、高清卡图网格与列表双视图、键盘翻页、返回顶部及完整单卡详情弹窗（高清原图、风味文本、画师、关联衍生牌跳转、发现池预览与我的卡组引用直达）。
- **战网个人双号免密切换**：仅通过安全读写战网官方 `Battle.net.config`（不存储密码、不读取内存、首次修改自动备份为 `.hearthlens.bak`（兼容保留已有 `.hsbuddy.bak` 备份）），支持个人自有账号最多保存 **2 个**（支持同邮箱国服与国际服分别保存）、自动区服同步、昵称与邮箱脱敏展示、炉石运行中安全确认与「登录新账号」自动清理战网登录态。

### 8. 扩展插件（双卡中心：HearthPilot 与 AI 军师/战后复盘）
- **零打包、低耦合、关闭零开销**：左侧导航栏「扩展插件」页面升级为同级极简双卡中心，所有插件独立部署在用户本机目录，HearthLens 本体不打包任何 Python / PyTorch / .NET 运行时或模型权重；关闭插件时 0 子进程、0 轮询开销。
- **插件一 — HearthPilot（只读建议模式）**：内置无头桥接脚本直接调用用户本地 HearthPilot 的 `client/` 模块（零改动原仓库、不弹出原生 Tkinter 窗口、不包含自动打牌与内存读写）。提供 GitHub 引导、一键 5 项环境体检（含 CUDA 加速检测与缺失项修复命令）、高级自定义 venv/Conda Python 与设备选择、以及离线 `Power.log` 回放测试。
- **HearthPilot 游戏内建议浮窗**：默认自动同步 HearthLens 当前追踪卡组（同时保留 HearthPilot 预设 Profile 切换），以 HearthLens 原生可拖拽透明浮窗完整呈现对手卡组推断、预估胜率（含局面直评）、斩杀提醒、换牌/发现抉择与回合打法推荐（含 Top 3 候选与胜率差）。开启后随《炉石传说》进程自动预热与回收，非标准模式（狂野等）自动静默暂停并隐藏。
- **插件二 — AI 军师与战后复盘助手（BYOK 通用大模型）**：支持 DeepSeek / OpenAI / Gemini / 本地 Ollama 快捷预设与自定义 OpenAI 兼容端点（自带 API Key，本地 Ollama 可留空）。局内提供独立透明浮窗，按需一键询问当前打法或起手留牌，**零自动请求、零自动烧 Token**；战后可一键生成结构化复盘报告并本地缓存，保留最近 50 局脱敏时间轴（SQLite schema v1 → v2 自动迁移）。全程 100% 纯官方日志只读，出站前剥离战网昵称、自定义卡组名、邮箱与本地路径，API Key 全链路脱敏。

### 9. 极简外观、单实例、关于炉境与日志诊断
- **全局浅色 / 深色 / 随系统主题**：主窗口与 Windows 原生标题栏联动换肤，透明浮窗支持独立浅色/深色/跟随主界面设置。
- **单实例互斥与持久化日志**：防止重复启动多个进程冲突（重复打开自动唤起已有窗口），并内置自动轮转运行日志（`logs\hearthlens.log`）与两步首次启动引导。
- **侧边栏左下角定稿**：精简为主题切换条 + 单行炉石状态卡片 + 异常才显的可点击日志提醒。
- **关于炉境**：侧边栏独立页面展示动态版本号、核心理念与隐私承诺、QQ 群/邮箱一键复制与受控白名单外链（已移除快速诊断卡片）。

---

## 技术栈

- **桌面框架**：Tauri v2（Rust）
- **前端界面**：React 19 + TypeScript + Tailwind CSS v4 + Vite 6 + Lucide Icons
- **数据存储**：SQLite（`rusqlite` 本地离线存储）
- **录屏与系统集成**：Windows Win32 API、Windows Graphics Capture（WGC）、WASAPI、Media Foundation

---

## 目录结构

```text
hearthlens/
├── src/                        # 前端 React + TypeScript
│   ├── App.tsx                 # 主窗口布局、主题切换、侧边栏与首次启动引导
│   ├── components/             # 卡组库、卡牌图鉴、环境卡组、战绩统计、战网账号、扩展插件、AI 复盘弹窗、计数器开关弹窗、回放播放器、系统设置、关于炉境
│   ├── overlay/                # 浮窗入口、牌库与对手面板、计时和场攻、留牌建议、HearthPilot / AI 军师浮窗、悬停预览
│   ├── lib/                    # Tauri 命令/事件封装、AI 军师预设、计数器过滤、留牌文案与段位工具、主题工具
│   └── types/                  # TypeScript 数据类型定义
├── tests/                      # 前端 Node 单测与回归测试（含 AI 军师、计数器开关、界面布局等）
├── src-tauri/                  # 后端 Rust
│   ├── src/
│   │   ├── lib.rs              # 启动与退出、应用状态、Tauri 命令注册
│   │   ├── commands/           # 按功能划分的 Tauri 命令
│   │   ├── background/         # 卡库加载、对局轮询与录屏调度、浮窗跟随、剪贴板监听
│   │   ├── card_browser.rs     # 卡牌图鉴内存查询、多维筛选与单卡详情组装
│   │   ├── ai_advisor.rs       # AI 军师与战后复盘（BYOK 通用大模型、出站脱敏、复盘缓存）
│   │   ├── hearthpilot.rs      # HearthPilot 外部插件进程管理、环境体检与 Job Object 回收
│   │   ├── deck_support.rs     # 卡组职业判定与导入预览
│   │   ├── game_updates.rs     # 主窗口对局摘要与追踪切换
│   │   ├── pending.rs          # 战绩与录像的待写入队列、异常恢复和文件清理重试
│   │   ├── recording_session.rs # 录屏收尾和战绩关联
│   │   ├── recording_files.rs  # 录像文件删除与保留策略
│   │   ├── replay.rs           # 本地录像回放协议与分段读取
│   │   ├── app_log.rs          # 自动轮转本地运行日志与 Panic 持久化
│   │   ├── data_migration.rs   # 旧版 HSBuddy 数据目录首次启动安全平滑迁移（仅拷贝、WAL 校验）
│   │   ├── parser.rs           # Power.log 事件解析器
│   │   ├── game_state.rs       # 对局事件、职业锁定、区域迁移和断线重连
│   │   ├── game_state/         # 回溯处理、牌库与场攻计算、浮窗快照、AI 上下文时间轴
│   │   ├── overlay_profiles.rs # 命名浮窗方案与布局切换
│   │   ├── counters/           # 41 项机制计数器权威目录与分类引擎（catalog 及各类实现）
│   │   ├── secret_engine.rs    # 奥秘候选与动作排除引擎
│   │   ├── discover_pool.rs    # 发现池规则与候选推理
│   │   ├── related_cards.rs    # 衍生牌与备牌关联解析
│   │   ├── deck_code.rs        # 炉石卡组代码编解码（含备牌）
│   │   ├── card_db.rs          # HearthstoneJSON 卡牌库缓存与中英词典
│   │   ├── log_watcher.rs      # Power/Decks/LoadingScreen 日志实时追踪
│   │   ├── log_config.rs       # 炉石 log.config 一键检测与安全配置
│   │   ├── recorder.rs         # WGC + DXGI GPU 零拷贝录屏（H.264/HEVC）、音频捕获与 FPS 监测
│   │   ├── overlay_win32.rs    # Win32 单实例互斥、窗口跟随、置前与滚轮穿透
│   │   ├── meta_browser.rs     # 环境卡组云端 HTTP 拉取、逻辑日缓存、本地解码与留牌查询
│   │   ├── bnet_account.rs     # 战网账号切换（配置原子读写、区服同步与进程管理）
│   │   ├── storage.rs          # SQLite 卡组/战绩/录像/留牌/账号/设置持久化
│   │   └── storage/            # SQLite schema（含 v2 时间轴与复盘表）与版本迁移
│   └── assets/                 # HearthPilot 无头桥接脚本
├── index.html                  # 主窗口 HTML 入口
├── overlay.html                # 透明游戏浮窗 HTML 入口
├── hearthlens.html             # 项目独立展示落地页
├── package.json
└── vite.config.ts
```

---

## 本地开发与构建

### 环境要求
- **操作系统**：Windows 10 / 11（x64）
- **Node.js**：推荐 24（前端测试需支持直接加载 TypeScript 的 Node.js 22.18+）
- **Rust**：1.77+（含 MSVC 工具链）
- **WebView2 Runtime**（Windows 11 默认自带）

### 安装依赖与启动开发模式
```powershell
npm.cmd ci
npm.cmd run tauri dev
```

### 运行测试与构建检查

推送到 `main` 和提交 PR 时，[Windows CI](.github/workflows/ci.yml) 会运行以下检查。网页测试使用 Playwright Core 和已安装的 Chrome，在独立临时环境中加载离线样例。使用 Edge 时可在 PowerShell 中先设置 `$env:HEARTHLENS_TEST_BROWSER = "msedge"`（仍向下兼容旧的 `HSBUDDY_TEST_BROWSER`）。

```powershell
npm.cmd test
npm.cmd run build
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

具备 Windows GPU 硬件编码环境时，可在 Rust 测试命令末尾追加 `-- --include-ignored`，同时验证 H.264 和 HEVC。

### 复测对局更新开销（Windows）

在项目根目录运行下列命令。第一条使用合成事件依次模拟换牌、密集出牌、局内空闲和重连结算，将快照写入 `src-tauri/target/game-updates.json`。第二条通过离线模拟的 Tauri 接口向两个实际 React 界面回放数据，统计对局更新次数、JSON 字节数与 React 提交次数。

```powershell
cargo run --locked --release --manifest-path src-tauri/Cargo.toml --example game_updates
node tests/measure-game-updates.mjs
```

要对比录屏开启时的开销，在第一条命令末尾加 `-- --record` 再运行两条命令。录屏源为基准程序自身的 720p 离屏测试窗口，成功结束后删除临时视频。原生程序输出快照生成耗时 P95、单核等效 CPU 占用和采样工作集峰值。读数只覆盖基准进程，实际游戏和 WebView2 负载需要另测。

### 复测高动态录屏与音画同步（Windows）

`av_sync` 在其他应用后方创建 1280×720 测试窗口，绘制 60 Hz 运动图案和二进制帧号。录制只针对该窗口和自身进程。加 `--tone` 会播放低音量提示音，默认无提示音。每次录制都在 `src-tauri/target/` 下生成独立 MP4，不写入个人录像库。

```powershell
cargo build --release --locked --manifest-path src-tauri/Cargo.toml --example av_sync
src-tauri/target/release/examples/av_sync.exe --seconds 12 --tone --source-only
src-tauri/target/release/examples/av_sync.exe --seconds 12 --tone
src-tauri/target/release/examples/av_sync.exe --seconds 12 --tone --hevc
```

时长可选 6 到 600 之间的偶数秒。第一条测试只运行图案和音频，后两条测试指定 H.264 和 HEVC。以输出中的实际编码器为准。CPU 百分比按单核计算，工作集每秒采样一次，两者均包含测试源本身。

可选的离线分析脚本需要 Python 和 PyAV。以下命令分析最新一份合成录像，PyAV 仅安装在构建目录内。

```powershell
python -m pip install --only-binary=:all: --target src-tauri/target/av-check av
$env:PYTHONPATH = 'src-tauri/target/av-check'
$clip = Get-ChildItem src-tauri/target/av-*.mp4 | Sort-Object LastWriteTime -Descending | Select-Object -First 1
python tests/check-av.py $clip.FullName --tone
```

分析无提示音的录像时去掉 `--tone`。可用 `--min-unique-fps` 和 `--max-offset-ms` 设置本机验收阈值。正偏差表示声音晚于画面，测量包含测试音播放链路的延迟。源帧号缺失可能来自绘制调度、窗口合成或采集，需和编码器丢帧计数分开看。

### 打包 Windows Release 绿色单文件
```powershell
npm.cmd run tauri build -- --no-bundle
```
当前默认仅输出绿色免安装单文件：
- 本地构建输出：`src-tauri/target/release/hearthlens.exe`（下载/复制后双击即可运行）
- GitHub Release 发布资产：`HearthLens-vX.Y.Z.exe`（自动附带版本号的绿色单文件，如 `HearthLens-v0.8.1.exe`）

---

## 数据目录与卸载说明

HearthLens（包含绿色单文件版 `hearthlens.exe`）**不会在程序所在目录产生残留文件，也不会写入 Windows 注册表**，所有本地数据集中存放在以下路径：

| 目录 | 触发时机 | 说明 |
| :--- | :--- | :--- |
| `%LocalAppData%\com.hearthlens.tracker\` | 启动即生成 | SQLite 数据库（`hearthlens.db`）、运行日志（`logs\hearthlens.log`）、卡牌缓存与云端环境分片缓存（`cache\`、`cache\meta_cloud\`）、可选插件桥接脚本（`plugins\`）、主窗口 WebView2 运行时数据（`EBWebView\`） |
| `%LocalAppData%\com.hearthlens.tracker\pending_persist_queue.json` | 写入或清理需重试时 | 待处理战绩和录像信息。处理完成后自动清理，损坏的队列保留为 `pending_persist_queue.invalid-*` |
| `%UserProfile%\Videos\HearthLens\` | 仅开启录屏并打对局时生成 | 对局 `.mp4` 录像文件（若在设置中修改了录像目录，则位于自定义目录）；数据库中已登记的旧 `Videos\HSBuddy\*.mp4` 路径继续原生可读、可播、可管理 |
| `%LocalAppData%\Blizzard\Hearthstone\` | 仅点击「一键配置炉石日志」时写入 | 合并写入炉石官方 `log.config`（首次修改前自动备份原文件为 `log.config.hearthlens.bak`） |
| `%AppData%\Battle.net\` | 仅使用「战网账号切换」时修改 | 更新战网 `Battle.net.config` 的登录列表与区服字段（首次修改前自动备份原文件为 `Battle.net.config.hearthlens.bak`） |

### 从旧版 HSBuddy 平滑迁移

首次启动 HearthLens 时，若新的数据目录中尚无 `hearthlens.db`，且检测到旧版 `%LocalAppData%\com.hsbuddy.tracker\hsbuddy.db`，会自动执行一次性平滑迁移：

- **仅拷贝、不修改旧目录**：旧目录与旧数据库保持原样，作为完整兜底备份保留；
- **WAL 完整性与校验**：先将旧数据库（含未 checkpoint 的 `-wal` / `-shm`）拷贝到临时副本，执行 `PRAGMA wal_checkpoint(TRUNCATE)` 合并并 `PRAGMA quick_check` 校验通过后原子落盘为 `hearthlens.db`；任一步失败会弹窗报错并退出，绝不静默创建空库；
- **待写入队列与缓存**：一并原子拷贝 `pending_persist_queue.json` 与 `cache\` 缓存文件（缓存失败仅记录脱敏日志，不阻断启动）；
- **兼容保留**：旧版 `Videos\HSBuddy\*.mp4` 录像路径继续可读可播，旧主题偏好（`hsbuddy.*` 本地存储键）、旧 `*.hsbuddy.bak` 备份与旧单实例互斥名均自动兼容。

### 彻底卸载步骤

1. **删除程序本体**：直接删除 `hearthlens.exe`（若曾使用早期安装版，可在 Windows「设置 → 应用 → 已安装的应用」中卸载 **HearthLens**）。
2. **清理软件自身数据与缓存**：删除整个 `%LocalAppData%\com.hearthlens.tracker\` 文件夹（在资源管理器地址栏粘贴该路径即可定位）；如仍保留旧版数据，可一并删除 `%LocalAppData%\com.hsbuddy.tracker\`。
3. **按需清理录屏文件**：删除 `%UserProfile%\Videos\HearthLens\`（或自定义的录像目录，以及旧版 `Videos\HSBuddy\`）。
4. **（可选）还原炉石 / 战网配置**：`log.config` 与 `Battle.net.config` 属于游戏与战网自身配置文件，一般无需清理；如需恢复到使用本软件前的状态，可将对应目录下的 `*.hearthlens.bak`（或旧版 `*.hsbuddy.bak`）备份文件重命名还原。

---

## 合规与隐私说明

- **纯官方日志方案**：所有对局信息均来自《炉石传说》官方开放的日志输出（`log.config`），绝不读取游戏进程内存或进行 DLL 注入。
- **完全本地存储**：卡组、战绩、录屏文件、卡牌缓存与设置全部保存在本机目录，无第三方账号登录或隐私数据上报。

---

## 联系与交流

使用过程中遇到 Bug、新机制计数需求或功能建议，欢迎通过以下方式交流反馈：

- **QQ 交流群**：`1128868170`
- **电子邮箱**：`pikaconan@qq.com`
- **问题反馈**：[GitHub Issues](https://github.com/Pikaconan/HearthLens/issues)

---

## 致谢

- 卡牌数据来源：[HearthstoneJSON](https://hearthstonejson.com/)
- 环境卡组数据源：[HSGuru](https://www.hsguru.com/)
- 可选扩展插件支持：[HearthPilot](https://github.com/AmazingAmbudance/HearthPilot)（AGPL-3.0 独立外部研究项目，由用户按需自行本地部署）
- 《炉石传说》及相关素材版权归 Blizzard Entertainment 所有，本项目为开源学习与辅助工具，与暴雪娱乐无官方关联。
