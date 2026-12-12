# HSBuddy — 炉石传说轻量化记牌器

**HSBuddy** 是一款基于 **Tauri v2 + Rust + React 19** 构建的 Windows 平台《炉石传说》桌面记牌器。项目坚持 **100% 纯官方日志解析**（`Power.log` / `Decks.log` / `LoadingScreen.log`），**不读取游戏内存、不注入游戏进程、不修改客户端文件**，兼具低资源占用与现代极简界面体验。

---

## 核心功能

### 1. 实时透明浮窗与智能显隐
- **双向卡牌追踪**：右侧追踪我方剩余牌库、手牌、已打出（含衍生牌）与抽牌概率；左侧追踪对手职业、手牌来源（起手留牌 / 抽牌 / 衍生 / 回手 / 复制 / 硬币）、费用与 Buff 变化及已打出卡牌，支持一键复制对手战网 ID。
- **坟场与牌库秩序**：内置坟场标签页（阵亡随从 / 已施放法术 / 弃牌 / 爆牌四分类）、探底牌库顶/底记忆、牛头人酋长/奇利亚斯备牌分组，以及宇宙卡组重复牌预警。
- **实时场攻计算器**：独立敌我场攻浮窗，准确区分休眠、冻结、突袭/冲锋、风怒与可攻击状态。
- **场景自适应与防遮挡**：自动跟随炉石窗口位置并仅在对局场景显示，切出游戏自动隐藏；仅在游戏运行时允许解锁浮窗拖拽，解锁后自动切至游戏画面避免其他窗口遮挡。

### 2. 回合计时与标准机制计数器
- **动态回合倒计时**：独立区分换牌阶段与正式对局各回合时长，临近烧绳自动高亮提醒。
- **竖向双列机制计数器**（整合于回合计时浮窗下方，我方/敌方分列排布，悬停查看详情）：
  - **克苏恩**：追踪 4 项技能完成度（愤怒 / 领域 / 凝视 / 仆从）及具体效果说明与累计触发次数。
  - **兆示**：追踪累计兆示次数与 1 阶（2 次）/ 满阶（4 次）升级状态，支持双倍/三倍战吼递进统计。
  - **死亡之翼减费**：追踪奥卓克希昂递进减费与手牌中实时 `COST` 校准。
  - **灌注 / 延系提醒 / 亚煞极随从法力（仅牌库含亚煞极时显示）/ 疲劳伤害提示**。

### 3. 奥秘推测与发现池预览
- **奥秘排除引擎**：根据对局内攻击、施法、打出随从等动作实时排除不可能触发的奥秘候选，支持标准/狂野卡池自动识别。
- **发现池实时预览**：触发发现抉择时自动展开当前职业与模式下的候选卡池与命中率估算；悬停卡牌可同时预览衍生关联牌。

### 4. 纯净对局录屏与帧率监测
- **纯净游戏画面录制**：基于 Windows Graphics Capture（WGC）+ 进程独占音频（WASAPI Process Loopback）+ Media Foundation 硬件编码，录制画面**不包含记牌器浮窗**；默认关闭，首次启动弹窗引导并提示 GPU/磁盘占用。
- **多画质档位与时间轴回放**：支持极高画质、原生分辨率 60fps、1080p 60fps 三档画质，对局内自动打点记录回合与断线重连节点，支持在「战绩统计」中配合时间轴跳转回放、收藏锁定与 FFmpeg 二次压缩。
- **实时帧率浮窗**：实时监测游戏帧率、1% Low 帧与编码帧率，支持常驻显示。

### 5. 战绩统计与环境卡组
- **多维度战绩复盘**：按标准 / 狂野 / 休闲模式筛选，统计总胜率、先后手胜率、各卡组与各职业对阵胜率、每日趋势日报与连续上分统计。
- **内嵌环境卡组（HSGuru / 驴子网）**：隔离式内嵌 WebView 同步驴子网热门卡组与环境排行，提供全中文原生卡片视图、最低样本量筛选、一键复制卡组代码及直接入库追踪，也支持随时切回原网页查看。

### 6. 极简外观与首次引导
- **全局浅色 / 深色 / 随系统主题**：主窗口与 Windows 原生标题栏联动换肤，透明浮窗支持独立浅色/深色/跟随主界面设置。
- **两步首次启动引导**：首次打开依次引导下载最新 HearthstoneJSON 全量卡牌数据与中英词典，并确认是否启用自动录屏。

---

## 技术栈

- **桌面框架**：Tauri v2（Rust）
- **前端界面**：React 19 + TypeScript + Tailwind CSS v4 + Vite 6 + Lucide Icons
- **数据存储**：SQLite（`rusqlite` 本地离线存储）
- **录屏与系统集成**：Windows Win32 API、Windows Graphics Capture（WGC）、WASAPI、Media Foundation

---

## 目录结构

```text
hsbuddy/
├── src/                        # 前端 React + TypeScript
│   ├── App.tsx                 # 主窗口布局、主题切换与首次启动引导
│   ├── components/             # 卡组库、环境卡组、战绩统计、回放播放器、系统设置
│   ├── overlay/                # 透明游戏浮窗独立入口与渲染逻辑
│   ├── lib/                    # Tauri 命令/事件封装与主题工具
│   └── types/                  # TypeScript 数据类型定义
├── src-tauri/                  # 后端 Rust
│   ├── src/
│   │   ├── lib.rs              # Tauri 命令注册、后台监听与窗口同步循环
│   │   ├── parser.rs           # Power.log 事件解析器
│   │   ├── game_state.rs       # 对局状态机（牌库/手牌/坟场/场攻/断线重连）
│   │   ├── counters.rs         # 标准模式机制计数器引擎
│   │   ├── secret_engine.rs    # 奥秘候选与动作排除引擎
│   │   ├── discover_pool.rs    # 发现池规则与候选推理
│   │   ├── related_cards.rs    # 衍生牌与备牌关联解析
│   │   ├── deck_code.rs        # 炉石卡组代码编解码（含备牌）
│   │   ├── card_db.rs          # HearthstoneJSON 卡牌库缓存与中英词典
│   │   ├── log_watcher.rs      # Power/Decks/LoadingScreen 日志实时追踪
│   │   ├── log_config.rs       # 炉石 log.config 一键检测与安全配置
│   │   ├── recorder.rs         # WGC 录屏、音频捕获与 FPS 监测
│   │   ├── overlay_win32.rs    # Win32 窗口跟随、置前与滚轮穿透
│   │   ├── meta_browser.rs     # HSGuru 内嵌 WebView 与原生数据解码
│   │   └── storage.rs          # SQLite 卡组/战绩/录像/设置持久化
│   └── assets/                 # HSGuru 注入脚本与样式
├── index.html                  # 主窗口 HTML 入口
├── overlay.html                # 透明游戏浮窗 HTML 入口
├── hsbuddy.html                # 项目独立展示落地页
├── package.json
└── vite.config.ts
```

---

## 本地开发与构建

### 环境要求
- **操作系统**：Windows 10 / 11（x64）
- **Node.js**：18+
- **Rust**：1.77+（含 MSVC 工具链）
- **WebView2 Runtime**（Windows 11 默认自带）

### 安装依赖与启动开发模式
```bash
npm install
npm run tauri dev
```

### 运行后端单元测试
```bash
cargo test --manifest-path src-tauri/Cargo.toml
```

### 打包 Windows Release 安装包
```bash
npm run tauri build
```
构建产物将生成于：
- 可执行文件：`src-tauri/target/release/hsbuddy.exe`
- NSIS 安装包：`src-tauri/target/release/bundle/nsis/`
- MSI 安装包：`src-tauri/target/release/bundle/msi/`

---

## 合规与隐私说明

- **纯官方日志方案**：所有对局信息均来自《炉石传说》官方开放的日志输出（`log.config`），绝不读取游戏进程内存或进行 DLL 注入。
- **完全本地存储**：卡组、战绩、录屏文件、卡牌缓存与设置全部保存在本机目录，无第三方账号登录或隐私数据上报。

---

## 联系与交流

使用过程中遇到 Bug、新机制计数需求或功能建议，欢迎通过以下方式交流反馈：

- **QQ 交流群**：`1128868170`
- **电子邮箱**：`pikaconan@qq.com`
- **问题反馈**：[GitHub Issues](https://github.com/Pikaconan/HSBuddy/issues)

---

## 致谢

- 卡牌数据来源：[HearthstoneJSON](https://hearthstonejson.com/)
- 环境卡组数据源：[HSGuru](https://www.hsguru.com/)
- 《炉石传说》及相关素材版权归 Blizzard Entertainment 所有，本项目为开源学习与辅助工具，与暴雪娱乐无官方关联。
