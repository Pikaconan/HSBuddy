---
description: HearthLens project guardrails, Windows/Tauri packaging invariants, Hearthstone Power.log rules, and meta cloud cache rules.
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
- **Release 资产**：GitHub Release 仅上传带版本号的绿色单文件 `HearthLens-vX.Y.Z.exe`（本地构建输出仍为 `src-tauri/target/release/hearthlens.exe`），不额外附带 `SHA256SUMS.txt` 或手写 SHA-256 校验段（GitHub 原生展示资产 SHA-256）。
- **工具链**：Windows PowerShell 中调用前端脚本使用 `npm.cmd`；验证 Rust 单元测试始终带 `--locked`（与 CI 一致），修改 `Cargo.toml` 版本号时必须同步更新 `Cargo.lock`。

## 3. 炉石 `Power.log` 与对局状态机不变量
- **开局职业锁定**：仅允许真实 `HERO` 实体确立并锁定双方开局职业（`player_class_locked`），禁止非英雄随从/法术的 `CONTROLLER`/`CLASS` 标签覆盖 `player_classes`，也禁止后续异职业衍生牌或变身英雄卡改写开局职业。
- **`HIDE_ENTITY` 回手优先于 `TAG_CHANGE`**：炉石在弹回敌方随从（如梦境、闷棍、冰冻陷阱）时会先输出 `HIDE_ENTITY(tag=ZONE value=HAND)` 再输出 `TAG_CHANGE(tag=ZONE value=HAND)`；`HideEntity` 分支必须同步处理 `PLAY -> HAND` 的 `BOUNCED` 标记与入场回合，避免后续 `TAG_CHANGE` 因 `prev_zone == "HAND"` 跳过。
- **幸运币识别**：必须同时兼容标准幸运币（`GAME_005`）与各类异画/皮肤幸运币（如 `*_COIN*`、0 费法术「幸运币」），且留牌建议中不展示幸运币卡片。
- **对战开始时卡牌**：检测到的敌方「对战开始时」卡牌归入 `opponent_known_deck` 并联动出牌扣除，不泄露在 `opponent_hand` 中。
- **场攻指示器**：不进行嘲讽判断与标签展示；敌方回合排除本回合刚入场的睡眠随从，并随敌方随从每次攻击（含风怒逐次攻击）动态扣减。

## 4. 环境卡组纯 HTTP 云端架构
- **禁止回退内嵌子 WebView2**：环境卡组必须保持纯 HTTP 直连 HearthLens-Data（Cloudflare Worker + KV）只读 JSON 契约（`/v1/manifest.json` 与 `/v1/snapshots/{sliceKey}.json`），不得重新引入内嵌子 WebView 构建、注入脚本、自定义协议动作或 Cloudflare 验证状态机。
- **默认数据源与 URL 校验**：正式默认数据源固化 `DEFAULT_META_API_BASE_URL = https://hearthlens-data.952716224.workers.dev`，仅允许 `HEARTHLENS_META_API_URL` 环境变量覆盖（开发调试用）；旧 `settings.meta_api_base_url` 字段保留反序列化兼容但不再生效，避免 UI 入口隐藏后锁死旧地址。URL 仅允许 `https://`（本地开发例外 `http://127.0.0.1` / `http://localhost`），拒绝凭据、查询串/片段、空白控制字符与路径穿越；`sliceKey` 与 manifest `path` 必须经过白名单字符与防穿越校验。
- **缓存与逻辑日**：缓存目录为 `%LocalAppData%\com.hearthlens.tracker\cache\meta_cloud\`；逻辑日按 UTC+8 每日 08:00 切日；当日缓存优先 0ms 返回，手动刷新发送 `If-None-Match` 并正确处理 `304`；网络失败绝不清空已有缓存，必须回退本地并给出清晰提示。
- **老设置兼容**：`AppSettings` 移除旧 `meta_last_url` / `meta_enhanced_style` / `meta_translate_zh` 后不得使用 `deny_unknown_fields`，旧库 JSON 中残留的 `metaLastUrl` / `metaEnhancedStyle` / `metaTranslateZh` 等键须静默忽略。
- **外链白名单**：前端外链统一走受控 `open_external_url` 命令，仅放行已知 HTTPS 目标（GitHub 仓库子路径、HearthstoneJSON、HSGuru 只读页面、HearthPilot），禁止 `window.open` 裸跳转。
