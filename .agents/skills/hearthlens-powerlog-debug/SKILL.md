---
name: hearthlens-powerlog-debug
description: >-
  Diagnostic runbook for reproducing and fixing Hearthstone Power.log tracking
  bugs in HearthLens (opponent class, opponent hand, tokens, secrets, board attack,
  or mechanic counters) using real local Hearthstone session logs.
---

# HearthLens `Power.log` 实战日志排障手册

当用户反馈实战对局中的记牌/手牌/职业/场攻/奥秘/衍生异常，并提到可查本机炉石日志时，按此流程快速定位根因，避免凭空猜测。

## 1. 定位最新对局日志
1. 查找最新的炉石会话目录（按目录名/修改时间降序）：
   - `C:\Program Files (x86)\Hearthstone\Logs\Hearthstone_*`
   - 备选：`C:\Program Files\Hearthstone\Logs`、`D:\Hearthstone\Logs`、`%LOCALAPPDATA%\Blizzard\Hearthstone\Logs`
2. 定位 `Power.log` 中各局起点：搜索 `GameState.DebugPrintPower() - CREATE_GAME` 及其行号，结合时间戳锁定目标对局。
3. **只看 `GameState.DebugPrintPower()` 与 `GameState.DebugPrintGame()`**，忽略 `PowerTaskList.DebugPrintPower()` 重复行。

## 2. 用真实 `GameState` 回放复现
不要仅靠肉眼读日志或手写近似脚本猜测；在 `src-tauri/tests/` 下创建临时回放测试（如 `tmp_replay_check.rs`）：
1. 加载本地卡牌缓存 `%LocalAppData%\com.hearthlens.tracker\cache`（`CardDb::load_from_disk_cache()`）。
2. 将目标 `Power.log` 逐行喂入 `hearthlens_lib::parser::parse_power_line` 与 `GameState::apply_event`。
3. 针对问题字段（如 `opponent_class`、`opponent_hand`、`opponent_ready_attack`、`opponent_known_deck`）在状态变化处打印时间戳、行号与原始日志行，直接复现 HearthLens 在实战中发给前端的精确快照。
4. 运行：`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --test tmp_replay_check -- --nocapture`

## 3. 清理临时文件并固化最小回归测试
1. 定位根因后，**立即删除** `src-tauri/tests/tmp_replay_check.rs`（绝不提交依赖本机路径的临时测试）。
2. 在 `src-tauri/src/game_state.rs` 的 `#[cfg(test)]` 模块中，用脱敏的最小 `Power.log` 片段编写独立单元测试覆盖该边界。
3. 运行全量 `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml` 确认所有测试通过且 0 warning。
