---
name: hearthlens-release
description: >-
  Standard release workflow for HearthLens portable Windows builds. Use when the
  user asks to bump the version, cut a release, tag vX.Y.Z, or trigger the
  GitHub Actions Release Portable Windows workflow.
---

# HearthLens（炉镜）发版工作流（Portable Windows）

当用户要求发布新版本（例如「发版 vX.Y.Z」「更新版本并发布 Release」）时，严格按以下步骤执行。

## 1. 盘点变更
1. 查看上一个标签至今的提交：
   `git log <prev_tag>..HEAD --oneline`
2. 确认工作区没有未意料到的临时文件（`git status --short`），且不改动或删除用户的 `docs/` 目录。

## 2. 同步版本号、更新日志与对外文档
将版本号 `X.Y.Z` 同步更新到以下全部 5 个文件（缺一不可，否则 CI `cargo test --locked` 会失败）：
1. `package.json`（`"version": "X.Y.Z"`）
2. `package-lock.json`（顶层与 `packages[""]` 两处 `"version": "X.Y.Z"`）
3. `src-tauri/Cargo.toml`（`version = "X.Y.Z"`）
4. `src-tauri/Cargo.lock`（`name = "hearthlens"` 对应的 `version = "X.Y.Z"`）
5. `src-tauri/tauri.conf.json`（`"version": "X.Y.Z"`，并确认保持 `bundle.active: false` 与 `targets: []`）

在 `CHANGELOG.md` 顶部新增对应版本段落（标题格式必须匹配 `release.yml` 正则 `^##\s+\[?v?X\.Y\.Z\]?(\s|$|\()`）：
```markdown
## vX.Y.Z (YYYY-MM-DD)

### 新增功能 / 体验优化 / 缺陷修复
- ...
```

若本版本包含用户可见的新增功能、交互变更或目录/数据路径变化，**必须同步更新以下两份对外展示文档**（同时严守 `AGENTS.md` 红线）：
1. `README.md`：更新核心功能说明、目录结构、数据目录与致谢；保持联系邮箱为纯文本 `pikaconan@qq.com`（不添加 `mailto:` 前缀）。
2. `hearthlens.html`：同步更新落地页 Hero 简介、核心亮点/生态卡片与交互描述（推送后由 `pages.yml` 自动部署，并保留 `_site/hsbuddy.html` 兼容副本）；不添加「发送邮件」按钮，页脚不展示 QQ 群与邮箱。

## 3. 发版前本地校验
1. 注入脚本语法校验：`npm.cmd run check:inject`
2. 前端类型检查、构建与纯 Node 单测：`npm.cmd run build` 及 `tests/*.test.mjs`
3. 干跑验证 `CHANGELOG.md` 截取结果非空且内容准确（使用与 `.github/workflows/release.yml` 一致的 PowerShell 正则）。
4. Rust 锁定依赖单元测试：`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml`（确认全部通过且 0 warning）。

## 4. 提交、打标签并触发自动发布
仅在用户明确要求发版/推送时执行，分步运行：
1. 若有未提交的功能/文档改动，先按语义提交（包含更新后的 `README.md`、`hearthlens.html` 等）；
2. `git add CHANGELOG.md package.json package-lock.json src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json`（如文档随发版提交则一并加入）
3. `git commit -m "chore: release vX.Y.Z"`
4. `git tag -a vX.Y.Z -m "Release vX.Y.Z"`
5. `git push origin main`
6. `git push origin vX.Y.Z`

完成后告知用户提交哈希、标签名以及 GitHub Actions / Releases 页面链接（`https://github.com/Pikaconan/HearthLens`）；若用户同时要求更新交接文档，再同步更新本地 `docs/HANDOFF.md`（已 gitignore，不提交）。
