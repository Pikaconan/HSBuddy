---
description: HearthLens project guardrails, Windows/Tauri packaging invariants, Hearthstone Power.log rules, and embedded WebView2 pitfalls.
---

# HearthLens（炉镜）项目协作规则

## 1. Git、文档与隐私红线
- **显式授权原则**：除非用户明确要求，否则不要执行 `git commit`、`git push` 或创建/推送 `git tag`。
- **保护本地目录**：不要删除或清理本地 `docs/` 目录（已在 `.gitignore` 中忽略）。
- **老数据兼容**：应用数据根目录为 `%LocalAppData%\com.hearthlens.tracker\`；旧版 `%LocalAppData%\com.hsbuddy.tracker\` 仅作为首次启动平滑迁移的只读来源，迁移只拷贝、绝不删除或修改旧目录/旧库。已有 `*.hsbuddy.bak` 备份、旧主题键 `hsbuddy.*`、旧单实例互斥名与旧录像路径均需保持向下兼容。
- **联系方式格式**：
  - `README.md` 中的联系邮箱保持纯文本（`pikaconan@qq.com`），不要添加 `mailto:` 前缀。
  - 落地页 `hearthlens.html` 不添加「发送邮件」按钮，页脚不展示 QQ 群与邮箱。
- **反滥用与隐私**：
  - 绝不绕过 Cloudflare / CAPTCHA / 人机验证；仅在界面中引导用户手动验证。
  - 战网账号切换上限严格维持 **2 个**；脱敏模式与诊断日志中禁止输出用户昵称或明文邮箱。

## 2. Windows 构建与打包约定
- **仅打绿色单文件**：当前预览阶段只构建便携式 `hearthlens.exe`（保持 `src-tauri/tauri.conf.json` 中 `bundle.active: false`、`targets: []`，保留 `icon`），不生成 MSI / NSIS 安装包。
- **Release 资产**：GitHub Release 仅上传 `hearthlens.exe`，不额外附带 `SHA256SUMS.txt` 或手写 SHA-256 校验段（GitHub 原生展示资产 SHA-256）。
- **工具链**：Windows PowerShell 中调用前端脚本使用 `npm.cmd`；验证 Rust 单元测试始终带 `--locked`（与 CI 一致），修改 `Cargo.toml` 版本号时必须同步更新 `Cargo.lock`。

## 3. 炉石 `Power.log` 与对局状态机不变量
- **开局职业锁定**：仅允许真实 `HERO` 实体确立并锁定双方开局职业（`player_class_locked`），禁止非英雄随从/法术的 `CONTROLLER`/`CLASS` 标签覆盖 `player_classes`，也禁止后续异职业衍生牌或变身英雄卡改写开局职业。
- **`HIDE_ENTITY` 回手优先于 `TAG_CHANGE`**：炉石在弹回敌方随从（如梦境、闷棍、冰冻陷阱）时会先输出 `HIDE_ENTITY(tag=ZONE value=HAND)` 再输出 `TAG_CHANGE(tag=ZONE value=HAND)`；`HideEntity` 分支必须同步处理 `PLAY -> HAND` 的 `BOUNCED` 标记与入场回合，避免后续 `TAG_CHANGE` 因 `prev_zone == "HAND"` 跳过。
- **幸运币识别**：必须同时兼容标准幸运币（`GAME_005`）与各类异画/皮肤幸运币（如 `*_COIN*`、0 费法术「幸运币」），且留牌建议中不展示幸运币卡片。
- **对战开始时卡牌**：检测到的敌方「对战开始时」卡牌归入 `opponent_known_deck` 并联动出牌扣除，不泄露在 `opponent_hand` 中。
- **场攻指示器**：不进行嘲讽判断与标签展示；敌方回合排除本回合刚入场的睡眠随从，并随敌方随从每次攻击（含风怒逐次攻击）动态扣减。

## 4. 嵌入式 WebView2（环境卡组 / 最新资讯）避坑准则
- **`sync_config` 必须带兜底引导**：Tauri v2 子 WebView 的 `initialization_script` 并非在所有导航/首载时机都可靠先执行，且跨页不会自动刷新配置；`sync_config` 必须采用 `if (window.__HEARTHLENS_*__) { setConfig(...); } else { fallback_boot }` 模式，并配合单调递增 `seq` 防止 `sessionStorage` 旧缓存反盖新配置。
- **Windows 随系统深色判断**：`set_theme(None)` 下 Tauri/Win32 `window.theme()` 可能误返浅色；`themeMode == "system"` 时后端应向网页传 `appIsDark: null`，交由同环境 WebView2 的 `window.matchMedia('(prefers-color-scheme: dark)')` 判定，与主界面保持一致。
- **网页反相深色 CSS 约束**：使用 `filter: invert(0.90) hue-rotate(180deg)` 时，`html` 反相前背景必须为 `#ffffff`（而非深色）；背景图二次反相仅作用于 `:empty` 封面节点，避免把包裹正文的容器反相回浅色；需通过 `MutationObserver` 防止 Vue/Nuxt/React Hydration 移除深色属性或 `<style>`。
