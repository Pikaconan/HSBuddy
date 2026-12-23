"""Headless JSON bridge for integrating HearthPilot into HearthLens without Tkinter.

Imports HearthPilot's own read-only `client/` modules directly from the user's
local HearthPilot installation, never imports `overlay.py` or `tkinter`, and
streams structured overlay state snapshots to HearthLens over stdout (UTF-8 JSON lines).
"""

import argparse
import json
import os
import sys
import threading
import time
from pathlib import Path

AUTO_PROFILE_ID = "__hearthlens_active__"

CLASS_NAMES_ZH = {
    "DEATHKNIGHT": "死亡骑士",
    "DEMONHUNTER": "恶魔猎手",
    "DRUID": "德鲁伊",
    "HUNTER": "猎人",
    "MAGE": "法师",
    "PALADIN": "圣骑士",
    "PRIEST": "牧师",
    "ROGUE": "潜行者",
    "SHAMAN": "萨满祭司",
    "WARLOCK": "术士",
    "WARRIOR": "战士",
}


def _read_json(path: Path):
    try:
        data = json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        return None
    return data if isinstance(data, dict) else None


def _deck_code_of(profile: dict) -> str:
    return (profile.get("custom_deck_code") or profile.get("deck_code") or "").strip()


def _format_candidate_score(candidate: dict, best: bool, legacy_unit: str = "分") -> str:
    delta = candidate.get("delta", 0)
    wp = candidate.get("winProb")
    winrate_delta = candidate.get("winrateDelta")
    score = "最优" if best else f"{delta:+.1f}分"
    if best and isinstance(wp, (int, float)):
        return f"{score} · 胜率{wp * 100:.1f}%"
    if isinstance(winrate_delta, (int, float)):
        return f"{score} / 胜率{winrate_delta * 100:+.1f}%"
    if isinstance(wp, (int, float)):
        return f"{score} / 胜率{wp * 100:.1f}%"
    return "最优" if best else f"{delta:+.1f}{legacy_unit}"


def _apply_backend_overrides(profile: dict, device: str) -> dict:
    cfg = dict(profile)
    raw_cmd = cfg.get("backend_command")
    if isinstance(raw_cmd, list) and raw_cmd:
        cmd = [str(arg) for arg in raw_cmd]
        first_norm = cmd[0].replace("\\", "/").rsplit("/", 1)[-1].lower()
        if first_norm in ("python", "python.exe", "python3", "python3.exe"):
            cmd[0] = sys.executable
        if device in ("cuda", "cpu", "mps"):
            replaced = False
            for idx, arg in enumerate(cmd):
                if arg == "--device" and idx + 1 < len(cmd):
                    cmd[idx + 1] = device
                    replaced = True
                    break
                if arg.startswith("--device="):
                    cmd[idx] = f"--device={device}"
                    replaced = True
                    break
            if not replaced:
                cmd.extend(["--device", device])
        cfg["backend_command"] = cmd
    return cfg


def _backend_signature(profile: dict):
    cmd = profile.get("backend_command")
    return (
        str(profile.get("backend_cwd") or ""),
        tuple(str(x) for x in cmd) if isinstance(cmd, list) else (),
        str(profile.get("model") or ""),
        str(profile.get("decks") or ""),
        str(profile.get("blend") or ""),
        str(profile.get("floor") or ""),
    )


class HeadlessHearthPilotBridge:
    def __init__(self, hp_root: Path, logs_root: str, device: str, initial_deck):
        self.hp_root = hp_root.resolve()
        self.client_dir = self.hp_root / "client"
        if str(self.client_dir) not in sys.path:
            sys.path.insert(0, str(self.client_dir))

        from decision_client import DecisionClient, extract_winrate
        from hs_config import (
            find_latest_power_log,
            find_latest_session_dir,
            find_logs_root,
        )
        from menu_tracker import MenuLogTracker
        from power_log_parser import PowerLogTracker
        from profiles import DEFAULT_GLOBAL_CONFIG, list_profiles, resolve_profile_config

        self._DecisionClient = DecisionClient
        self._extract_winrate = extract_winrate
        self._find_latest_power_log = find_latest_power_log
        self._find_latest_session_dir = find_latest_session_dir
        self._find_logs_root = find_logs_root
        self._MenuLogTracker = MenuLogTracker
        self._PowerLogTracker = PowerLogTracker
        self._DEFAULT_GLOBAL_CONFIG = DEFAULT_GLOBAL_CONFIG
        self._list_profiles = list_profiles
        self._resolve_profile_config = resolve_profile_config

        self.logs_root_override = (logs_root or "").strip()
        self.device = (device or "auto").strip().lower()
        self.stdout_lock = threading.Lock()
        self.tracker_lock = threading.Lock()
        self.request_lock = threading.Lock()

        self.cfg = self._load_config()
        self.names = _read_json(self.client_dir / "card_names_zh.json") or {}
        self.base_profile_name, self.base_profile = self._resolve_profile_config(self.cfg)
        self.synced_deck = self._normalize_deck(initial_deck)
        self.active_profile_id = AUTO_PROFILE_ID
        self.effective_profile = self._build_effective_profile(self.active_profile_id)
        self.active_backend_sig = None

        self.tracker = self._new_tracker(self.effective_profile)
        self.menu_tracker = self._MenuLogTracker()

        self.running = True
        self.paused = False
        self.paused_reason = None
        self.boot_gen = 0
        self.daemon = None
        self.model_ready = False
        self.boot_error = None
        self.req_seq = 0
        self.replay_seq = 0
        self.replay_pending_path = None
        self.replay_active = False
        self.history_catchup = False
        self.last_scheduled_sig = None
        self.turn_eval_count = 0
        self.last_eval_turn = -1

        self.state = {
            "running": True,
            "modelReady": False,
            "phase": "booting",
            "dotColor": "amber",
            "title": f"{self.effective_profile['deck_name']} 助手",
            "activeProfile": self.active_profile_id,
            "activeProfileLabel": self._profile_label(self.active_profile_id),
            "profiles": self._build_profile_entries(),
            "inGame": False,
            "pausedReason": None,
            "posteriorText": "等待炉石对局",
            "winrate": {
                "text": "预估胜率：--",
                "winProb": None,
                "neuralWinProb": None,
                "tone": "muted",
            },
            "lethalBanner": None,
            "responseKind": "none",
            "mulligan": None,
            "choose": None,
            "advise": None,
            "footer": "正在启动 HearthPilot 引擎…",
            "lastError": None,
            "updatedAt": int(time.time() * 1000),
        }

    def _load_config(self) -> dict:
        raw = _read_json(self.client_dir / "config.json")
        if raw is None:
            raw = _read_json(self.client_dir / "config.example.json") or {}
        cfg = {**self._DEFAULT_GLOBAL_CONFIG, **raw}
        if "active_profile" not in raw and not cfg.get("profiles"):
            cfg["active_profile"] = cfg.get("deck_name")
        cfg["active_profile"], _ = self._resolve_profile_config(cfg)
        return cfg

    @staticmethod
    def _normalize_deck(raw):
        if not isinstance(raw, dict):
            return None
        name = str(raw.get("name") or "").strip()
        code = str(raw.get("deckCode") or raw.get("deck_code") or "").strip()
        cards = raw.get("ownDeckCards") or raw.get("own_deck_cards") or []
        if not isinstance(cards, list):
            cards = []
        cards = [str(c).strip() for c in cards if str(c).strip()]
        if not name and not code and not cards:
            return None
        return {
            "name": name or "当前卡组",
            "deck_code": code,
            "own_deck_cards": cards,
        }

    def _build_effective_profile(self, profile_id: str) -> dict:
        if profile_id == AUTO_PROFILE_ID:
            _, base = self._resolve_profile_config(self.cfg, self.base_profile_name)
            merged = dict(base)
            if self.synced_deck:
                merged["deck_name"] = self.synced_deck["name"]
                merged["deck_code"] = self.synced_deck["deck_code"]
                merged["custom_deck_code"] = self.synced_deck["deck_code"]
                if self.synced_deck["own_deck_cards"]:
                    merged["own_deck_cards"] = list(self.synced_deck["own_deck_cards"])
            return _apply_backend_overrides(merged, self.device)
        _, pcfg = self._resolve_profile_config(self.cfg, profile_id)
        return _apply_backend_overrides(pcfg, self.device)

    def _profile_label(self, profile_id: str) -> str:
        if profile_id == AUTO_PROFILE_ID:
            if self.synced_deck:
                return f"跟随卡组 · {self.synced_deck['name']}"
            return f"跟随卡组（默认 {self.base_profile['deck_name']}）"
        return profile_id

    def _build_profile_entries(self):
        auto_deck_name = (
            self.synced_deck["name"] if self.synced_deck else self.base_profile["deck_name"]
        )
        entries = [
            {
                "id": AUTO_PROFILE_ID,
                "label": self._profile_label(AUTO_PROFILE_ID),
                "deckName": auto_deck_name,
                "hasModel": bool((self.base_profile.get("model") or "").strip()),
                "isAuto": True,
            }
        ]
        for name in self._list_profiles(self.cfg):
            _, pcfg = self._resolve_profile_config(self.cfg, name)
            entries.append(
                {
                    "id": name,
                    "label": name,
                    "deckName": str(pcfg.get("deck_name") or name),
                    "hasModel": bool((pcfg.get("model") or "").strip()),
                    "isAuto": False,
                }
            )
        return entries

    def _new_tracker(self, profile: dict):
        return self._PowerLogTracker(
            deck_name=profile["deck_name"],
            own_deck_cards=profile.get("own_deck_cards", []),
            deck_code=_deck_code_of(profile),
        )

    def _cname(self, cid: str) -> str:
        if not cid:
            return ""
        return self.tracker.live_names.get(cid) or self.names.get(cid, cid)

    def _fmt_step(self, step: dict) -> str:
        t = step.get("type", "")
        src = self._cname(step.get("source", ""))
        tgt = self._cname(step.get("target", ""))
        if t == "END_TURN":
            return "结束回合"
        if t == "PLAY_CARD":
            return f"打出【{src}】" + (f" → {tgt}" if tgt else "")
        if t == "PREPARE_CARD":
            return f"预备【{src}】"
        if t == "TRADE_CARD":
            return f"交易【{src}】"
        if t == "MINION_ATTACK":
            return f"【{src}】攻击 → {tgt}"
        if t == "HERO_ATTACK":
            return f"英雄攻击 → {tgt}"
        if t == "HERO_POWER":
            return "英雄技能" + (f" → {tgt}" if tgt else "")
        if t == "ACTIVATE_LOCATION":
            return f"激活地标【{src}】" + (f" → {tgt}" if tgt else "")
        if t == "ACTIVATE_OLD_GOD":
            ab = self._cname(step.get("ability", "")) if step.get("ability") else ""
            ab_txt = f" · {ab}" if ab else ""
            return f"激活古神【{src}】{ab_txt}" + (f" → {tgt}" if tgt else "")
        if t == "CHOOSE":
            return "发现 / 抉择（弹出选项后自动推荐）"
        return f"{t} {src}" + (f" → {tgt}" if tgt else "")

    def _emit_state(self):
        self.state["updatedAt"] = int(time.time() * 1000)
        payload = {"event": "state", "state": self.state}
        line = json.dumps(payload, ensure_ascii=False)
        with self.stdout_lock:
            try:
                sys.stdout.write(line + "\n")
                sys.stdout.flush()
            except OSError:
                self.running = False

    def _refresh_profile_fields(self):
        deck_name = self.effective_profile["deck_name"]
        self.state["title"] = f"{deck_name} 助手"
        self.state["activeProfile"] = self.active_profile_id
        self.state["activeProfileLabel"] = self._profile_label(self.active_profile_id)
        self.state["profiles"] = self._build_profile_entries()

    def _set_winrate(self, resp):
        resp = resp or {}
        wp = resp.get("winProb")
        nwp = resp.get("neuralWinProb")
        text, tone = "预估胜率：--", "muted"
        if isinstance(wp, (int, float)):
            text = f"预估胜率：{wp * 100:.1f}%"
            if isinstance(nwp, (int, float)) and (
                abs(nwp - wp) >= 0.0005 or resp.get("type") != "winrate"
            ):
                text += f" (局面直评 {nwp * 100:.1f}%)"
            tone = "good" if wp >= 0.55 else "mid" if wp >= 0.45 else "bad"
        self.state["winrate"] = {
            "text": text,
            "winProb": float(wp) if isinstance(wp, (int, float)) else None,
            "neuralWinProb": float(nwp) if isinstance(nwp, (int, float)) else None,
            "tone": tone,
        }

    def _set_posterior(self, post):
        ptxt = " · ".join(
            f"{x['deck']} {int(round(x['prob'] * 100))}%" for x in (post or [])
        )
        self.state["posteriorText"] = "对手推断：" + (ptxt or "样本不足")

    def _clear_advice(self, message: str):
        self.state["posteriorText"] = message
        self._set_winrate(None)
        self.state["lethalBanner"] = None
        self.state["responseKind"] = "none"
        self.state["mulligan"] = None
        self.state["choose"] = None
        self.state["advise"] = None
        self.turn_eval_count = 0
        self.last_eval_turn = -1

    def _invalidate_advice(self):
        self.req_seq += 1
        self.last_scheduled_sig = None

    def _start_model(self):
        with self.tracker_lock:
            self.boot_gen += 1
            generation = self.boot_gen
            old_daemon = self.daemon
            self.daemon = None
            self.model_ready = False
            self.boot_error = None
            profile = dict(self.effective_profile)
            self.active_backend_sig = _backend_signature(profile)
            self.state["modelReady"] = False
            self.state["phase"] = "booting"
            self.state["dotColor"] = "amber"
            self.state["lastError"] = None
            self.state["footer"] = f"正在加载模型：{profile['deck_name']}…"
            self._emit_state()
        threading.Thread(
            target=self._boot_model,
            args=(generation, profile, old_daemon),
            daemon=True,
        ).start()

    def _boot_model(self, generation: int, profile: dict, old_daemon=None):
        if old_daemon is not None:
            try:
                old_daemon.stop()
            except Exception:
                pass
        daemon = None
        error = None
        dot = "emerald"
        phase = "ready"
        message = f"模型已就绪：{profile['deck_name']}"
        if not (profile.get("model") or "").strip():
            dot, phase, error = "amber", "error", "当前配置尚未指定模型"
        else:
            try:
                daemon = self._DecisionClient(profile, self.client_dir)
                daemon.start()
            except Exception as exc:
                if daemon is not None:
                    try:
                        daemon.stop()
                    except Exception:
                        pass
                    daemon = None
                dot, phase = "rose", "error"
                brief = str(exc).strip().splitlines()
                error = f"引擎启动失败：{brief[-1][:180]}" if brief else "引擎启动失败"

        pending_replay = None
        with self.tracker_lock:
            current = self.running and generation == self.boot_gen
            if current:
                self.daemon = daemon
                self.model_ready = daemon is not None
                self.boot_error = error
                self.last_scheduled_sig = None
                self.state["modelReady"] = self.model_ready
                self.state["phase"] = phase
                self.state["dotColor"] = dot
                self.state["lastError"] = error
                self.state["footer"] = error or message
                if self.model_ready and self.replay_pending_path:
                    if self.history_catchup:
                        # Always defer to history catch-up completion first: an
                        # instantaneous historical game_start/COMPLETE state must
                        # not cancel the queued replay before EOF.
                        self.state["footer"] = "历史日志追平中，完成后自动开始离线回放…"
                    elif self._live_game_active_locked():
                        self.replay_pending_path = None
                        self.state["footer"] = "实战对局进行中，已取消排队的离线回放"
                    else:
                        pending_replay = self.replay_pending_path
                        self.replay_pending_path = None
                elif not self.model_ready:
                    self.replay_pending_path = None
                self._emit_state()
        if pending_replay:
            self._replay_file(pending_replay)
        if not current and daemon is not None:
            try:
                daemon.stop()
            except Exception:
                pass

    def _apply_profile_change(self, profile_id: str, force_reboot: bool = False):
        valid_ids = {AUTO_PROFILE_ID, *self._list_profiles(self.cfg)}
        if profile_id not in valid_ids:
            return
        with self.tracker_lock:
            self.active_profile_id = profile_id
            next_profile = self._build_effective_profile(profile_id)
            next_sig = _backend_signature(next_profile)
            self.effective_profile = next_profile
            self.tracker.set_deck(
                next_profile["deck_name"],
                next_profile.get("own_deck_cards", []),
                _deck_code_of(next_profile),
            )
            self._invalidate_advice()
            self._refresh_profile_fields()
            needs_reboot = (
                force_reboot
                or self.active_backend_sig != next_sig
                or (self.daemon is None and self.boot_error is not None)
            )
            if needs_reboot:
                self._clear_advice("正在切换模型…")
                self._emit_state()
            else:
                if self.model_ready:
                    self.state["footer"] = f"已切换卡组：{next_profile['deck_name']}"
                self._emit_state()
        if needs_reboot:
            self._start_model()

    def _sync_active_deck(self, raw_deck):
        normalized = self._normalize_deck(raw_deck)
        with self.tracker_lock:
            if normalized == self.synced_deck:
                return
            self.synced_deck = normalized
            if self.active_profile_id == AUTO_PROFILE_ID:
                next_profile = self._build_effective_profile(AUTO_PROFILE_ID)
                self.effective_profile = next_profile
                self.tracker.set_deck(
                    next_profile["deck_name"],
                    next_profile.get("own_deck_cards", []),
                    _deck_code_of(next_profile),
                )
                self._invalidate_advice()
            self._refresh_profile_fields()
            self._emit_state()

    def _set_paused(self, paused: bool, reason=None):
        with self.tracker_lock:
            next_reason = (str(reason).strip() or None) if paused else None
            if self.paused == paused and self.paused_reason == next_reason:
                return
            self.paused = paused
            self.paused_reason = next_reason
            self.state["pausedReason"] = next_reason
            if paused:
                self._invalidate_advice()
            self._emit_state()

    @staticmethod
    def _advise_meta(request: dict):
        if request.get("type") != "advise":
            return None
        hero = request["ownHero"]
        return {
            "turn": request["turn"],
            "mana_avail": hero["baseMana"] + hero["tempMana"] - hero["usedMana"],
            "mana_total": hero["baseMana"],
            "hand_count": len(request["ownHand"]),
        }

    def _submit_advice(self, request: dict):
        self.req_seq += 1
        seq = self.req_seq
        daemon = self.daemon
        threading.Thread(
            target=self._run_request,
            args=(request, seq, daemon),
            daemon=True,
        ).start()

    def _run_request(self, request: dict, seq: int, daemon):
        try:
            with self.request_lock:
                with self.tracker_lock:
                    if seq != self.req_seq or not self.running or daemon is None:
                        return
                    self.state["phase"] = "evaluating"
                    self.state["dotColor"] = "amber"
                    self.state["footer"] = "正在评估当前局面…"
                    self._emit_state()
                response = dict(daemon.request(request))
            response["_req_seq"] = seq
            response["_meta"] = self._advise_meta(request)
            if request.get("type") == "mulligan":
                response["_mulligan_meta"] = {
                    "opponentClass": request.get("opponentClass", ""),
                    "hasCoin": bool(request.get("hasCoin")),
                }
            with self.tracker_lock:
                if seq == self.req_seq and self.running:
                    self._apply_response(response)
                    self._emit_state()
        except Exception:
            with self.tracker_lock:
                if seq == self.req_seq and self.running:
                    self.state["phase"] = "error"
                    self.state["dotColor"] = "rose"
                    self.state["footer"] = "局面评估失败"
                    self._emit_state()

    def _apply_response(self, resp: dict, offline_replay: bool = False):
        if not resp.get("ok"):
            self.state["phase"] = "error"
            self.state["dotColor"] = "rose"
            if offline_replay:
                reason = resp.get("error") or resp.get("errorMessage") or resp.get("message")
                reason_text = str(reason).strip() if reason is not None else ""
                footer = (
                    f"离线回放评估失败：{reason_text[:160]}"
                    if reason_text
                    else "离线回放评估失败"
                )
                self.state["footer"] = footer
                self.state["lastError"] = footer
            else:
                self.state["footer"] = "评估失败"
            return

        self.state["phase"] = "ready"
        self.state["dotColor"] = "emerald"
        self.state["lastError"] = None
        rtype = resp.get("type")

        if rtype == "mulligan":
            self.state["lethalBanner"] = None
            mm = resp.get("_mulligan_meta") or {}
            opp_cls = CLASS_NAMES_ZH.get(
                str(mm.get("opponentClass", "")).upper(),
                mm.get("opponentClass", ""),
            )
            order_txt = "后手" if mm.get("hasCoin") else "先手"
            if opp_cls:
                self.state["posteriorText"] = f"换牌阶段建议 · 对手：{opp_cls} · {order_txt}"
            else:
                self.state["posteriorText"] = "换牌阶段建议"

            def map_cards(items):
                out = []
                for c in items or []:
                    cid = c.get("CardId") or c.get("cardId") or ""
                    out.append(
                        {
                            "cardId": cid,
                            "name": self._cname(cid),
                            "cost": int(c.get("Cost", c.get("cost", 0)) or 0),
                        }
                    )
                return out

            self.state["responseKind"] = "mulligan"
            self.state["mulligan"] = {
                "keep": map_cards(resp.get("keep")),
                "replace": map_cards(resp.get("replace")),
            }
            self.state["choose"] = None
            self.state["advise"] = None
            self.state["footer"] = "换牌建议已生成"
            return

        if rtype == "choose":
            self._set_winrate(resp)
            self.state["lethalBanner"] = None
            src_name = self._cname(resp.get("source", ""))
            self.state["posteriorText"] = (
                f"发现 / 抉择建议（来源：{src_name}）" if src_name else "发现 / 抉择建议"
            )
            options = []
            for i, opt in enumerate(resp.get("options", []), start=1):
                cid = opt.get("cardId", "")
                score = _format_candidate_score(opt, i == 1, legacy_unit="")
                has_wr = any(
                    isinstance(opt.get(k), (int, float)) for k in ("winProb", "winrateDelta")
                )
                options.append(
                    {
                        "index": i,
                        "cardId": cid,
                        "name": self._cname(cid),
                        "cost": int(opt.get("cost", 0) or 0),
                        "scoreText": score if (not opt.get("lethal") or has_wr) else "",
                        "lethal": bool(opt.get("lethal")),
                        "isBest": i == 1,
                    }
                )
            self.state["responseKind"] = "choose"
            self.state["choose"] = {"sourceName": src_name, "options": options}
            self.state["mulligan"] = None
            self.state["advise"] = None
            ms = resp.get("elapsedMs", 0) or 0
            self.state["footer"] = f"发现推荐完成 · {ms / 1000:.2f} 秒"
            return

        # Advise response
        self._set_winrate(resp)
        self._set_posterior(resp.get("posterior"))
        self.state["lethalBanner"] = "⚡ 发现本回合斩杀！" if resp.get("lethal") else None

        meta_line = None
        meta = resp.get("_meta")
        if meta:
            t_num = meta["turn"]
            if t_num != self.last_eval_turn:
                self.last_eval_turn = t_num
                self.turn_eval_count = 1
            else:
                self.turn_eval_count += 1
            ts = time.strftime("%H:%M:%S")
            meta_line = (
                f"T{t_num} · 剩余 {meta['mana_avail']}/{meta['mana_total']} 费"
                f" · 手牌 {meta['hand_count']} 张"
                f" · 本回合第 {self.turn_eval_count} 次实时重算 ({ts})"
            )

        line = resp.get("line") or []
        next_step = self._fmt_step(line[0]) if line else None
        follow_ups = [
            {"index": i, "text": self._fmt_step(step)}
            for i, step in enumerate(line[1:], start=2)
        ]
        cands = []
        for idx, c in enumerate((resp.get("candidates") or [])[:3]):
            cands.append(
                {
                    "text": self._fmt_step(c["step"]),
                    "scoreText": _format_candidate_score(c, idx == 0),
                    "isBest": idx == 0,
                }
            )
        warns = [str(w) for w in (resp.get("warnings") or []) if str(w).strip()]

        self.state["responseKind"] = "advise"
        self.state["mulligan"] = None
        self.state["choose"] = None
        self.state["advise"] = {
            "metaLine": meta_line,
            "rerankerChanged": bool(resp.get("rerankerChanged")),
            "nextStep": next_step,
            "followUps": follow_ups,
            "candidates": cands,
            "warnings": warns,
        }
        ms = resp.get("elapsedMs", 0) or 0
        nodes = resp.get("nodes", 0) or 0
        self.state["footer"] = (
            f"评估完成 · {nodes} 节点 · {ms / 1000:.2f} 秒 · {self.effective_profile['deck_name']}"
        )

    def _manual_advise(self):
        with self.tracker_lock:
            if self.paused:
                self.state["footer"] = self.paused_reason or "当前模式不支持 HearthPilot，已暂停"
                self._emit_state()
                return
            if not self.tracker.in_game:
                self.state["footer"] = "当前未检测到进行中的对局"
                self._emit_state()
                return
            if not self.model_ready:
                self.state["footer"] = self.boot_error or "模型尚未就绪"
                self._emit_state()
                return
            request = self.tracker.advisor_request()
            self._submit_advice(request or self.tracker.build_advise_request())

    def _manual_winrate(self):
        with self.tracker_lock:
            if self.paused:
                self.state["footer"] = self.paused_reason or "当前模式不支持 HearthPilot，已暂停"
                self._emit_state()
                return
            if not self.tracker.in_game:
                self.state["footer"] = "当前未检测到进行中的对局"
                self._emit_state()
                return
            if self.daemon is None or not self.model_ready:
                self.state["footer"] = self.boot_error or "模型尚未就绪"
                self._emit_state()
                return
            match = self.tracker.match_generation
            generation = self.boot_gen
            daemon = self.daemon
            self.state["footer"] = "正在评估当前胜率…"
            self._emit_state()

        def worker():
            try:
                with self.tracker_lock:
                    if (
                        generation != self.boot_gen
                        or match != self.tracker.match_generation
                        or not self.tracker.in_game
                    ):
                        return
                    req = self.tracker.build_winrate_request()
                resp = daemon.predict_winrate(req) or {}
            except Exception:
                resp = {"ok": False}

            with self.tracker_lock:
                if (
                    generation != self.boot_gen
                    or match != self.tracker.match_generation
                    or not self.tracker.in_game
                ):
                    return
                if resp.get("ok") is False:
                    self.state["footer"] = "胜率评估失败"
                else:
                    self._set_winrate(resp)
                    if "posterior" in resp:
                        self._set_posterior(resp["posterior"])
                    elapsed = (resp.get("elapsedMs") or 0) / 1000
                    wr_info = self._extract_winrate(resp)
                    source = wr_info.get("source") or "winrate"
                    self.state["footer"] = f"胜率评估完成 · {elapsed:.2f} 秒 · {source}"
                self._emit_state()

        threading.Thread(target=worker, daemon=True).start()

    def _live_game_active_locked(self) -> bool:
        return bool(self.tracker.in_game or self.state.get("inGame"))

    def _cancel_replay_locked(self) -> bool:
        had_replay = self.replay_active or self.replay_pending_path is not None
        self.replay_pending_path = None
        self.replay_active = False
        self.replay_seq += 1
        return had_replay

    def _replay_file(self, path_str: str):
        path = Path(path_str)
        if not path.is_file():
            with self.tracker_lock:
                self.state["footer"] = "未找到指定的 Power.log 文件"
                self._emit_state()
            return
        with self.tracker_lock:
            if self.history_catchup:
                # Cold-start history catch-up: keep the replay queued until EOF
                # so historical game_start events cannot swallow it.
                self.replay_pending_path = path_str
                self.state["footer"] = "正在追平历史日志，完成后自动开始离线回放…"
                self._emit_state()
                return
            if self._live_game_active_locked():
                self.replay_pending_path = None
                self.state["footer"] = "实战对局进行中，暂不执行离线回放"
                self._emit_state()
                return
            if not self.model_ready or self.daemon is None:
                if self.boot_error is None:
                    self.replay_pending_path = path_str
                    self.state["footer"] = "引擎预热中，就绪后自动开始离线回放…"
                else:
                    self.state["footer"] = self.boot_error
                self._emit_state()
                return
            self.replay_seq += 1
            seq = self.replay_seq
            self.replay_active = True
            daemon = self.daemon
            profile = dict(self.effective_profile)
            self.state["phase"] = "evaluating"
            self.state["dotColor"] = "amber"
            self.state["footer"] = "正在解析离线日志…"
            self._emit_state()

        def worker():
            tracker = self._new_tracker(profile)
            request = None
            last_signature = None
            try:
                with path.open(encoding="utf-8", errors="replace") as stream:
                    for line in stream:
                        with self.tracker_lock:
                            if seq != self.replay_seq or self._live_game_active_locked():
                                return
                        tracker.feed_line(line)
                        if tracker.block_depth == 0 and tracker.is_our_main_turn():
                            signature = tracker.state_signature()
                            if signature is not None and signature != last_signature:
                                last_signature = signature
                                request = tracker.build_advise_request()
                with self.tracker_lock:
                    if seq != self.replay_seq:
                        return
                    if self._live_game_active_locked():
                        self.replay_active = False
                        self.state["footer"] = "实战对局开始，已作废离线回放"
                        self._emit_state()
                        return
                if request:
                    self._run_replay_request(request, seq, daemon)
                else:
                    with self.tracker_lock:
                        if seq == self.replay_seq and not self._live_game_active_locked():
                            self.replay_active = False
                            self.state["phase"] = "ready"
                            self.state["dotColor"] = "amber"
                            self.state["footer"] = "日志中未解析到我方回合"
                            self._emit_state()
            except Exception:
                with self.tracker_lock:
                    if seq == self.replay_seq and not self._live_game_active_locked():
                        self.replay_active = False
                        self.state["phase"] = "error"
                        self.state["dotColor"] = "rose"
                        self.state["footer"] = "无法回放日志"
                        self._emit_state()

        threading.Thread(target=worker, daemon=True).start()

    def _run_replay_request(self, request: dict, seq: int, daemon):
        """Run an offline replay request on its own sequence/result lane so it can
        never overwrite a live match's advice or `inGame` state."""
        try:
            with self.request_lock:
                with self.tracker_lock:
                    if (
                        seq != self.replay_seq
                        or not self.running
                        or daemon is None
                        or self._live_game_active_locked()
                    ):
                        return
                    self.replay_active = True
                response = dict(daemon.request(request))
                response["_req_seq"] = seq
                response["_meta"] = self._advise_meta(request)
                if request.get("type") == "mulligan":
                    response["_mulligan_meta"] = {
                        "opponentClass": request.get("opponentClass", ""),
                        "hasCoin": bool(request.get("hasCoin")),
                    }
                with self.tracker_lock:
                    if (
                        seq == self.replay_seq
                        and self.running
                        and not self._live_game_active_locked()
                    ):
                        self.replay_active = False
                        self._apply_response(response, offline_replay=True)
                        self._emit_state()
                    elif seq == self.replay_seq:
                        self.replay_active = False
        except Exception:
            with self.tracker_lock:
                if seq == self.replay_seq and not self._live_game_active_locked():
                    self.replay_active = False
                    self.state["phase"] = "error"
                    self.state["dotColor"] = "rose"
                    self.state["footer"] = "离线回放评估失败"
                    self._emit_state()

    def _finish_history_catchup(self):
        """Called when the initial catch-up read of Power.log reaches EOF."""
        pending_to_start = None
        with self.tracker_lock:
            if not self.history_catchup:
                return
            self.history_catchup = False
            if self.replay_pending_path:
                if self._live_game_active_locked():
                    self.replay_pending_path = None
                    self.state["footer"] = "历史日志追平后检测到进行中的实战对局，已取消排队的离线回放"
                    self._emit_state()
                elif self.model_ready and self.daemon is not None:
                    pending_to_start = self.replay_pending_path
                    self.replay_pending_path = None
                    self.state["footer"] = "历史日志已追平，正在开始离线回放…"
                    self._emit_state()
                else:
                    self.state["footer"] = "历史日志已追平，离线回放已排队，模型就绪后自动开始"
                    self._emit_state()
        if pending_to_start:
            self._replay_file(pending_to_start)

    def _feed_live_line(self, line: str):
        with self.tracker_lock:
            try:
                event = self.tracker.feed_line(line)
            except (ValueError, TypeError, KeyError, IndexError):
                return
            if event and event[0] in ("game_start", "game_over"):
                self._invalidate_advice()
                if event[0] == "game_start":
                    had_replay = False
                    if not self.history_catchup:
                        had_replay = self._cancel_replay_locked()
                    self.menu_tracker.mark_gameplay()
                    self.state["inGame"] = True
                    self._clear_advice("对局开始，等待局面…")
                    if had_replay:
                        self.state["footer"] = "实战对局已开始，已作废未完成的离线回放"
                else:
                    self.tracker.in_game = False
                    self.state["inGame"] = False
                    self._clear_advice("本局结束，等待下一局…")
                    if self.replay_pending_path:
                        self.state["footer"] = "本局结束 · 离线回放仍在排队，模型就绪后自动开始"
                self._emit_state()

    def _poll_menu(self, session: Path):
        labels = {"LOGIN": "登录", "HUB": "主菜单", "TOURNAMENT": "对战菜单", "GAMEPLAY": "对局"}
        with self.tracker_lock:
            previous = self.menu_tracker.scene
            self.menu_tracker.poll(session)
            scene = self.menu_tracker.scene
            if scene != previous and scene in labels:
                self.state["footer"] = f"炉石状态：{labels[scene]}"
                if self.menu_tracker.prev_scene == "GAMEPLAY" and scene in (
                    "LOGIN",
                    "HUB",
                    "TOURNAMENT",
                ):
                    self.tracker.in_game = False
                    self.state["inGame"] = False
                    self._invalidate_advice()
                    self._clear_advice("本局结束，等待下一局…")
                self._emit_state()

    def _request_current_advice(self):
        with self.tracker_lock:
            tracker = self.tracker
            if self.paused or not self.model_ready or not tracker.in_game:
                return
            choice = tracker.pending_choice
            request = None
            if tracker.mulligan_offer or (choice and choice["type"] in ("GENERAL", "TARGET")):
                request = tracker.advisor_request()
                if request is None and choice and choice["type"] in ("GENERAL", "TARGET"):
                    return
            if request is not None and request["type"] in ("choose", "mulligan"):
                signature = (
                    request["type"],
                    tracker.match_generation,
                    tracker.advisor_choice_id(request),
                    request,
                )
            elif not tracker.block_depth and tracker.is_our_main_turn():
                state_sig = tracker.state_signature()
                if state_sig is None:
                    return
                signature = ("advise", tracker.match_generation, state_sig)
            else:
                if self.last_scheduled_sig is not None and not tracker.block_depth:
                    self._invalidate_advice()
                return
            if signature != self.last_scheduled_sig:
                self.last_scheduled_sig = signature
                self._submit_advice(request or tracker.build_advise_request())

    def _watch_power_log(self):
        active_file = None
        active_session = None
        stream = None
        next_scan = 0.0
        next_menu_poll = 0.0
        try:
            while self.running:
                now = time.monotonic()
                configured_root = self.logs_root_override or self.cfg.get("logs_root") or None
                if now >= next_scan:
                    next_scan = now + (1.0 if stream is None else 2.0)
                    try:
                        logs_root = self._find_logs_root(configured_root)
                        session = self._find_latest_session_dir(logs_root)
                        latest = (
                            session / "Power.log"
                            if session
                            else self._find_latest_power_log(logs_root)
                        )
                        changed = (
                            active_session != session
                            or active_file != latest
                            or (
                                stream is not None
                                and latest is not None
                                and latest.stat().st_size < stream.tell()
                            )
                        )
                        if changed:
                            if stream is not None:
                                stream.close()
                                stream = None
                            active_session = session
                            active_file = latest
                            with self.tracker_lock:
                                self.tracker.reset()
                                self.menu_tracker = self._MenuLogTracker()
                                self._invalidate_advice()
                                self.state["inGame"] = False
                                self._clear_advice("等待炉石对局")
                                self._emit_state()
                            next_menu_poll = 0.0
                        if stream is None and latest is not None and latest.is_file():
                            stream = latest.open("rb")
                            with self.tracker_lock:
                                self.history_catchup = True
                                if self.model_ready:
                                    if self.replay_pending_path:
                                        self.state["footer"] = (
                                            "模型已就绪 · 正在追平历史日志，完成后自动开始离线回放…"
                                        )
                                    else:
                                        self.state["footer"] = (
                                            "模型已就绪 · 正在追平历史 Power.log…"
                                        )
                                    self._emit_state()
                    except OSError:
                        if stream is not None:
                            stream.close()
                            stream = None
                        active_file = None

                if active_session is not None and now >= next_menu_poll:
                    next_menu_poll = now + 0.25
                    try:
                        self._poll_menu(active_session)
                    except OSError:
                        pass

                if stream is None:
                    time.sleep(0.20)
                    continue

                offset = stream.tell()
                try:
                    line = stream.readline()
                    if line.endswith(b"\n"):
                        self._feed_live_line(line.decode("utf-8", errors="replace"))
                        continue
                    if line:
                        # Partial (non-newline-terminated) trailing line: rewind
                        # to wait for the rest, but if this was the only content
                        # left during history catch-up, EOF is reached for the
                        # current historical snapshot.
                        stream.seek(offset)
                        if self.history_catchup:
                            self._finish_history_catchup()
                    else:
                        self._finish_history_catchup()
                        self._request_current_advice()
                except OSError:
                    stream.close()
                    stream = None
                    active_file = None
                time.sleep(0.12)
        finally:
            if stream is not None:
                stream.close()

    def _handle_command(self, msg: dict):
        cmd = str(msg.get("cmd") or "").strip().lower()
        if cmd == "manual_advise":
            self._manual_advise()
        elif cmd == "manual_winrate":
            self._manual_winrate()
        elif cmd == "select_profile":
            profile_id = str(msg.get("profile") or AUTO_PROFILE_ID)
            self._apply_profile_change(profile_id, force_reboot=False)
        elif cmd == "sync_active_deck":
            self._sync_active_deck(msg.get("deck"))
        elif cmd == "set_paused":
            self._set_paused(bool(msg.get("paused")), msg.get("reason"))
        elif cmd == "replay_file":
            self._replay_file(str(msg.get("path") or ""))
        elif cmd == "restart":
            self._start_model()
        elif cmd == "ping":
            self._emit_state()
        elif cmd == "shutdown":
            self.running = False

    def run(self):
        self._emit_state()
        self._start_model()
        log_thread = threading.Thread(target=self._watch_power_log, daemon=True)
        log_thread.start()
        try:
            for raw in sys.stdin:
                if not self.running:
                    break
                raw = raw.strip()
                if not raw:
                    continue
                try:
                    msg = json.loads(raw)
                except ValueError:
                    continue
                if isinstance(msg, dict):
                    self._handle_command(msg)
                if not self.running:
                    break
        finally:
            self.running = False
            with self.tracker_lock:
                daemon = self.daemon
                self.daemon = None
            if daemon is not None:
                try:
                    daemon.stop()
                except Exception:
                    pass


def main():
    parser = argparse.ArgumentParser(description="HearthLens headless HearthPilot bridge")
    parser.add_argument("--hp-root", required=True, type=Path)
    parser.add_argument("--logs-root", default="")
    parser.add_argument("--device", default="auto")
    parser.add_argument("--active-deck-json", default="")
    args = parser.parse_args()

    initial_deck = None
    if args.active_deck_json:
        try:
            initial_deck = json.loads(args.active_deck_json)
        except ValueError:
            initial_deck = None

    bridge = HeadlessHearthPilotBridge(
        hp_root=args.hp_root,
        logs_root=args.logs_root,
        device=args.device,
        initial_deck=initial_deck,
    )
    bridge.run()


if __name__ == "__main__":
    main()
