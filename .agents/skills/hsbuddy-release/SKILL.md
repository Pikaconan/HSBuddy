---
name: hsbuddy-release
description: >-
  Standard release workflow for HSBuddy portable Windows builds. Use when the
  user asks to bump the version, cut a release, tag vX.Y.Z, or trigger the
  GitHub Actions Release Portable Windows workflow.
---

# HSBuddy 发版工作流（Portable Windows）

当用户要求发布新版本（例如「发版 vX.Y.Z」「更新版本并发布 Release」）时，严格按以下步骤执行。

## 1. 盘点变更
1. 查看上一个标签至今的提交：
   `git log <prev_tag>..HEAD --oneline`
2. 确认工作区没有未意料到的临时文件（`git status --short`），且不改动或删除用户的 `docs/` 目录。

## 2. 同步版本号与更新日志
将版本号 `X.Y.Z` 同步更新到以下全部 5 个文件（缺一不可，否则 CI `cargo test --locked` 会失败）：
1. `package.json`（`"version": "X.Y.Z"`）
2. `package-lock.json`（顶层与 `packages[""]` 两处 `"version": "X.Y.Z"`）
3. `src-tauri/Cargo.toml`（`version = "X.Y.Z"`）
4. `src-tauri/Cargo.lock`（`name = "hsbuddy"` 对应的 `version = "X.Y.Z"`）
5. `src-tauri/tauri.conf.json`（`"version": "X.Y.Z"`，并确认保持 `bundle.active: false` 与 `targets: []`）

在 `CHANGELOG.md` 顶部新增对应版本段落（标题格式必须匹配 `release.yml` 正则 `^##\s+\[?v?X\.Y\.Z\]?(\s|$|\()`）：
```markdown
## vX.Y.Z (YYYY-MM-DD)

### 新增功能 / 体验优化 / 缺陷修复
- ...
```

## 3. 发版前本地校验
1. 前端类型检查与构建：`npm.cmd run build`
2. 干跑验证 `CHANGELOG.md` 截取结果非空且内容准确（使用与 `.github/workflows/release.yml` 一致的 PowerShell 正则）。
3. Rust 锁定依赖单元测试：`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml`（确认全部通过且 0 warning）。

## 4. 提交、打标签并触发自动发布
仅在用户明确要求发版/推送时执行，分步运行：
1. `git add CHANGELOG.md package.json package-lock.json src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json`
2. `git commit -m "chore: release vX.Y.Z"`
3. `git tag -a vX.Y.Z -m "Release vX.Y.Z"`
4. `git push origin main`
5. `git push origin vX.Y.Z`

完成后告知用户提交哈希、标签名以及 GitHub Actions / Releases 页面链接。
