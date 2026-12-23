import React, { useCallback, useEffect, useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  Cpu,
  ExternalLink,
  FileSearch,
  FolderOpen,
  Play,
  Plug,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Terminal,
  Wrench,
  XCircle,
  Zap,
} from "lucide-react";
import {
  isHearthPilotReplayCompleted,
  resolveHearthPilotReplayFailure,
} from "../lib/hearthpilot";
import { api, events } from "../lib/tauri";
import type {
  AppSettings,
  HearthPilotEnvCheck,
  HearthPilotState,
} from "../types/tracker";

const HP_REPO_URL = "https://github.com/AmazingAmbudance/HearthPilot";
const HP_RELEASES_URL = "https://github.com/AmazingAmbudance/HearthPilot/releases";
const REPLAY_SUBMITTED_NOTICE =
  "已提交离线 Power.log 回放，模型就绪后将在下方展示推演结果。";

const SETUP_STEPS = [
  {
    step: 1,
    title: "获取 HearthPilot 仓库源码",
    desc: "克隆到本地任意目录（或从 GitHub 下载 ZIP 解压）",
    command: "git clone https://github.com/AmazingAmbudance/HearthPilot.git",
  },
  {
    step: 2,
    title: "安装 Python 3.10+ 与 PyTorch 依赖",
    desc: "在 HearthPilot 根目录（或专属 venv / conda 环境）执行",
    command: "python -m pip install -r requirements.txt",
  },
  {
    step: 3,
    title: "安装 .NET 10 SDK 并编译 FasterStone 模拟器",
    desc: "需 .NET 10.0.402 或更高版本，在 HearthPilot 根目录构建 Release",
    command: "dotnet build exp/Experiment.csproj -c Release",
  },
  {
    step: 4,
    title: "下载训练好的模型权重",
    desc: "前往 GitHub Releases 下载 hearthpilot-r12a-eotv3-mild-18k.pt，放入 checkpoints/ 目录",
    command: null,
  },
];

interface PluginsPageProps {
  settings: AppSettings | null;
  hearthstoneRunning: boolean;
  onSettingsChanged: (s: AppSettings) => void;
}

export const PluginsPage: React.FC<PluginsPageProps> = ({
  settings,
  hearthstoneRunning,
  onSettingsChanged,
}) => {
  const [rootInput, setRootInput] = useState(settings?.hearthpilotRoot ?? "");
  const [pythonInput, setPythonInput] = useState(settings?.hearthpilotPythonPath ?? "");
  const [device, setDevice] = useState<string>(settings?.hearthpilotDevice ?? "auto");
  const [showGuide, setShowGuide] = useState(true);
  const [showAdvanced, setShowAdvanced] = useState(false);

  const [envCheck, setEnvCheck] = useState<HearthPilotEnvCheck | null>(null);
  const [checkingEnv, setCheckingEnv] = useState(false);
  const [hpState, setHpState] = useState<HearthPilotState | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ kind: "ok" | "err" | "info"; text: string } | null>(null);
  const [copiedCmd, setCopiedCmd] = useState<string | null>(null);

  useEffect(() => {
    setRootInput(settings?.hearthpilotRoot ?? "");
    setPythonInput(settings?.hearthpilotPythonPath ?? "");
    setDevice(settings?.hearthpilotDevice ?? "auto");
  }, [
    settings?.hearthpilotRoot,
    settings?.hearthpilotPythonPath,
    settings?.hearthpilotDevice,
  ]);

  // Reconcile the replay submission notice with the backend state so a
  // cancelled/rejected/failed replay never keeps showing "will appear after warmup".
  useEffect(() => {
    if (
      !notice ||
      notice.kind !== "info" ||
      notice.text !== REPLAY_SUBMITTED_NOTICE
    ) {
      return;
    }
    const footer = hpState?.footer ?? "";
    const failure = resolveHearthPilotReplayFailure({
      phase: hpState?.phase,
      footer,
      lastError: hpState?.lastError,
    });
    if (failure) {
      setNotice({ kind: "err", text: failure });
    } else if (
      hpState &&
      isHearthPilotReplayCompleted({
        responseKind: hpState.responseKind,
        footer,
        inGame: hpState.inGame,
      })
    ) {
      setNotice({
        kind: "ok",
        text: "离线 Power.log 回放推演已完成，结果见下方预览。",
      });
    }
  }, [hpState, notice]);

  useEffect(() => {
    let active = true;
    api
      .getHearthPilotState()
      .then((st) => {
        if (active) setHpState(st);
      })
      .catch(() => {});
    const unlistenPromise = events.onHearthPilotState((st) => {
      if (active) setHpState(st);
    });
    return () => {
      active = false;
      void unlistenPromise.then((fn) => fn());
    };
  }, []);

  const enabled = Boolean(settings?.hearthpilotEnabled);

  const persistPatch = useCallback(
    async (patch: Partial<AppSettings>) => {
      const saved = await api.patchSettings(patch);
      onSettingsChanged(saved);
      return saved;
    },
    [onSettingsChanged]
  );

  const runEnvCheck = useCallback(
    async (overrideRoot?: string, overridePy?: string, overrideDevice?: string) => {
      const r = (overrideRoot ?? rootInput).trim();
      const py = (overridePy ?? pythonInput).trim();
      const dev = overrideDevice ?? device;
      setCheckingEnv(true);
      setNotice(null);
      try {
        const res = await api.checkHearthPilotEnv(r, py || null, dev);
        setEnvCheck(res);
        if (res.ready) {
          setShowGuide(false);
          setNotice({ kind: "ok", text: "环境体检全部通过！可以开启开关或测试连接。" });
        } else {
          setNotice({ kind: "info", text: "仍有未就绪项，请按下方提示补齐对应步骤。" });
        }
        return res;
      } catch (err) {
        setNotice({ kind: "err", text: `环境体检失败：${String(err)}` });
        return null;
      } finally {
        setCheckingEnv(false);
      }
    },
    [rootInput, pythonInput, device]
  );

  const handleSavePaths = useCallback(
    async (nextRoot = rootInput, nextPy = pythonInput, nextDevice = device) => {
      try {
        await persistPatch({
          hearthpilotRoot: nextRoot.trim(),
          hearthpilotPythonPath: nextPy.trim(),
          hearthpilotDevice: nextDevice,
        });
      } catch (err) {
        setNotice({ kind: "err", text: `保存配置失败：${String(err)}` });
      }
    },
    [rootInput, pythonInput, device, persistPatch]
  );

  const handleToggleEnabled = async () => {
    if (!settings) return;
    const nextEnabled = !enabled;
    if (nextEnabled && !rootInput.trim()) {
      setNotice({ kind: "err", text: "请先填写或选择本地 HearthPilot 根目录后再开启。" });
      return;
    }
    setBusyAction("toggle");
    setNotice(null);
    try {
      await persistPatch({
        hearthpilotRoot: rootInput.trim(),
        hearthpilotPythonPath: pythonInput.trim(),
        hearthpilotDevice: device,
        hearthpilotEnabled: nextEnabled,
      });
      if (nextEnabled) {
        setNotice({
          kind: "ok",
          text: hearthstoneRunning
            ? "已启用 HearthPilot，检测到炉石运行中，正在后台预热引擎…"
            : "已启用 HearthPilot，启动《炉石传说》后将自动拉起并预热引擎。",
        });
      } else {
        setNotice({ kind: "info", text: "已关闭 HearthPilot 并回收后台进程。" });
      }
    } catch (err) {
      setNotice({ kind: "err", text: `切换开关失败：${String(err)}` });
    } finally {
      setBusyAction(null);
    }
  };

  const handleBrowseFolder = async () => {
    try {
      const picked = await api.pickLocalPath("folder", rootInput.trim() || null);
      if (!picked) return;
      setRootInput(picked);
      await handleSavePaths(picked, pythonInput, device);
      await runEnvCheck(picked, pythonInput, device);
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  };

  const handleBrowsePython = async () => {
    try {
      const picked = await api.pickLocalPath("python", rootInput.trim() || null);
      if (!picked) return;
      setPythonInput(picked);
      await handleSavePaths(rootInput, picked, device);
      await runEnvCheck(rootInput, picked, device);
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  };

  const handleCopyCommand = async (cmd: string) => {
    try {
      await api.copyToClipboard(cmd);
      setCopiedCmd(cmd);
      window.setTimeout(() => {
        setCopiedCmd((cur) => (cur === cmd ? null : cur));
      }, 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  const handleOpenExternal = async (url: string) => {
    try {
      await api.openPluginUrl(url);
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  };

  const handleTestConnection = async () => {
    if (!rootInput.trim()) {
      setNotice({ kind: "err", text: "请先填写 HearthPilot 根目录。" });
      return;
    }
    setBusyAction("test");
    setNotice(null);
    try {
      await handleSavePaths();
      const st = await api.hearthPilotAction("test_connection");
      setHpState(st);
      setNotice({
        kind: "info",
        text: "已触发引擎预热测试（首次加载模型约需数秒，状态将实时更新）。",
      });
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    } finally {
      setBusyAction(null);
    }
  };

  const handleReplayTest = async () => {
    if (!rootInput.trim()) {
      setNotice({ kind: "err", text: "请先填写 HearthPilot 根目录。" });
      return;
    }
    try {
      const picked = await api.pickLocalPath("log_file", null);
      if (!picked) return;
      setBusyAction("replay");
      setNotice(null);
      await handleSavePaths();
      const st = await api.hearthPilotAction("replay_file", picked);
      setHpState(st);
      setNotice({
        kind: "info",
        text: REPLAY_SUBMITTED_NOTICE,
      });
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    } finally {
      setBusyAction(null);
    }
  };

  const handleRestart = async () => {
    setBusyAction("restart");
    setNotice(null);
    try {
      await handleSavePaths();
      const st = await api.hearthPilotAction("restart");
      setHpState(st);
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    } finally {
      setBusyAction(null);
    }
  };

  const statusBadge = (() => {
    if (!enabled && !hpState?.running) {
      return {
        text: "未启用",
        cls: "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-tertiary)]",
        dot: "bg-slate-400",
      };
    }
    if (hpState?.phase === "error") {
      return {
        text: "引擎异常",
        cls: "border-rose-500/35 bg-rose-500/12 text-rose-600 dark:text-rose-300",
        dot: "bg-rose-500",
      };
    }
    if (hpState?.phase === "booting") {
      return {
        text: "引擎预热中",
        cls: "border-amber-500/35 bg-amber-500/12 text-amber-600 dark:text-amber-300",
        dot: "bg-amber-400 animate-pulse",
      };
    }
    if (hpState?.phase === "evaluating") {
      return {
        text: "正在评估",
        cls: "border-sky-500/35 bg-sky-500/12 text-sky-600 dark:text-sky-300",
        dot: "bg-sky-400 animate-pulse",
      };
    }
    if (hpState?.modelReady) {
      return {
        text: "模型已就绪",
        cls: "border-emerald-500/35 bg-emerald-500/12 text-emerald-600 dark:text-emerald-300",
        dot: "bg-emerald-500",
      };
    }
    return {
      text: "已启用 · 待机中",
      cls: "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]",
      dot: "bg-[var(--accent)]",
    };
  })();

  const winrateToneCls =
    hpState?.winrate.tone === "good"
      ? "text-emerald-600 dark:text-emerald-300"
      : hpState?.winrate.tone === "mid"
        ? "text-amber-600 dark:text-amber-300"
        : hpState?.winrate.tone === "bad"
          ? "text-rose-600 dark:text-rose-300"
          : "text-[var(--text-secondary)]";

  return (
    <div className="mx-auto max-w-4xl space-y-5">
      {/* Page Header */}
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="flex items-center gap-2 text-xl font-bold tracking-tight text-[var(--text-primary)]">
            <Plug className="h-5 w-5 text-[var(--accent)]" />
            扩展插件
          </h1>
          <p className="mt-1 text-xs text-[var(--text-secondary)]">
            管理独立部署在本机的第三方增强插件。HearthLens 仅通过只读协议对接，不打包重型运行时，关闭时零内存占用。
          </p>
        </div>
      </div>

      {/* Plugin Card: HearthPilot */}
      <section className="apple-card rounded-2xl p-5 space-y-5">
        {/* Card Header + Enable Switch */}
        <div className="flex flex-wrap items-start justify-between gap-4 border-b border-[var(--border)] pb-4">
          <div className="flex items-start gap-3 min-w-0">
            <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)] border border-[var(--accent-border)]">
              <Cpu className="h-5 w-5" />
            </div>
            <div className="min-w-0 space-y-1.5">
              <div className="flex flex-wrap items-center gap-2">
                <h2 className="text-base font-bold text-[var(--text-primary)]">
                  HearthPilot
                </h2>
                <span className="rounded-full border border-[var(--border)] bg-[var(--bg-subtle)] px-2 py-0.5 text-[10px] font-medium text-[var(--text-secondary)]">
                  AI 决策建议
                </span>
                <span className="rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-[10px] font-medium text-emerald-600 dark:text-emerald-300">
                  仅官方日志只读
                </span>
                <span className="rounded-full border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 text-[10px] font-medium text-amber-600 dark:text-amber-300">
                  仅标准模式
                </span>
                <span
                  className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[10px] font-semibold ${statusBadge.cls}`}
                >
                  <span className={`h-1.5 w-1.5 rounded-full ${statusBadge.dot}`} />
                  {statusBadge.text}
                </span>
              </div>
              <p className="text-xs leading-relaxed text-[var(--text-secondary)]">
                接入开源项目 <span className="font-mono font-medium">AmazingAmbudance/HearthPilot</span>（AGPL-3.0），
                在游戏内直接以 HearthLens 透明浮窗原样展示回合打法推荐、起手留牌、发现抉择、斩杀提醒、对手卡组推断与实时胜率。
                不包含自动打牌与内存读写；开启后随《炉石传说》自动启停，狂野/非标准模式自动静默暂停。
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2.5 shrink-0">
            <span className="text-xs font-medium text-[var(--text-secondary)]">
              {enabled ? "已开启" : "已关闭"}
            </span>
            <button
              type="button"
              role="switch"
              aria-checked={enabled}
              disabled={busyAction === "toggle" || !settings}
              onClick={handleToggleEnabled}
              className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full transition-colors ${
                enabled ? "bg-[var(--accent)]" : "bg-[var(--border-strong)]"
              } disabled:opacity-50`}
            >
              <span
                className={`inline-block h-4.5 w-4.5 transform rounded-full bg-white shadow-sm transition-transform ${
                  enabled ? "translate-x-5.5" : "translate-x-1"
                }`}
              />
            </button>
          </div>
        </div>

        {/* Feedback banner */}
        {notice && (
          <div
            className={`flex items-center gap-2 rounded-xl border px-3.5 py-2.5 text-xs ${
              notice.kind === "ok"
                ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-200"
                : notice.kind === "err"
                  ? "border-rose-500/30 bg-rose-500/10 text-rose-700 dark:text-rose-200"
                  : "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
            }`}
          >
            {notice.kind === "ok" ? (
              <CheckCircle2 className="h-4 w-4 shrink-0" />
            ) : notice.kind === "err" ? (
              <AlertTriangle className="h-4 w-4 shrink-0" />
            ) : (
              <Sparkles className="h-4 w-4 shrink-0" />
            )}
            <span>{notice.text}</span>
          </div>
        )}

        {/* Step 1: Installation Guide */}
        <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg-subtle)]/70 p-4 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <button
              type="button"
              onClick={() => setShowGuide((v) => !v)}
              className="flex items-center gap-1.5 text-xs font-bold text-[var(--text-primary)] cursor-pointer"
            >
              {showGuide ? (
                <ChevronDown className="h-4 w-4 text-[var(--text-secondary)]" />
              ) : (
                <ChevronRight className="h-4 w-4 text-[var(--text-secondary)]" />
              )}
              安装指引（无需修改 HearthPilot 源码，HearthLens 直接无头调用其后端）
            </button>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => handleOpenExternal(HP_REPO_URL)}
                className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
              >
                <ExternalLink className="h-3 w-3" />
                GitHub 仓库
              </button>
              <button
                type="button"
                onClick={() => handleOpenExternal(HP_RELEASES_URL)}
                className="apple-btn-primary inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] font-semibold cursor-pointer"
              >
                <ExternalLink className="h-3 w-3" />
                下载模型权重
              </button>
            </div>
          </div>

          {showGuide && (
            <div className="grid gap-2.5 pt-1">
              {SETUP_STEPS.map((s) => (
                <div
                  key={s.step}
                  className="flex flex-col gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] px-3.5 py-2.5"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="text-xs font-semibold text-[var(--text-primary)]">
                      <span className="mr-1.5 inline-flex h-4 w-4 items-center justify-center rounded-full bg-[var(--accent-soft)] text-[10px] font-bold text-[var(--accent-text)]">
                        {s.step}
                      </span>
                      {s.title}
                    </div>
                    <span className="text-[11px] text-[var(--text-tertiary)]">{s.desc}</span>
                  </div>
                  {s.command && (
                    <div className="flex items-center justify-between gap-2 rounded-lg border border-[var(--border)] bg-[var(--bg-subtle)] px-2.5 py-1.5 font-mono text-[11px] text-[var(--text-primary)]">
                      <span className="truncate select-all">{s.command}</span>
                      <button
                        type="button"
                        onClick={() => handleCopyCommand(s.command!)}
                        className="inline-flex shrink-0 items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-sans font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] cursor-pointer"
                      >
                        {copiedCmd === s.command ? (
                          <>
                            <Check className="h-3 w-3 text-emerald-500" />
                            已复制
                          </>
                        ) : (
                          <>
                            <Copy className="h-3 w-3" />
                            复制
                          </>
                        )}
                      </button>
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Step 2: Local Path & Environment Check */}
        <div className="space-y-3">
          <div className="space-y-1.5">
            <label className="text-xs font-semibold text-[var(--text-primary)]">
              HearthPilot 本地根目录
            </label>
            <div className="flex flex-wrap items-center gap-2">
              <input
                type="text"
                value={rootInput}
                onChange={(e) => setRootInput(e.target.value)}
                onBlur={() => void handleSavePaths()}
                placeholder="例如：D:\Tools\HearthPilot（包含 client/、exp/、checkpoints/ 的目录）"
                className="flex-1 min-w-[260px] rounded-xl border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 py-2 font-mono text-xs text-[var(--text-primary)] placeholder:text-[var(--text-tertiary)] focus:border-[var(--accent)] focus:outline-none"
              />
              <button
                type="button"
                onClick={handleBrowseFolder}
                className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer"
              >
                <FolderOpen className="h-3.5 w-3.5" />
                浏览目录
              </button>
              <button
                type="button"
                disabled={checkingEnv}
                onClick={() => {
                  void handleSavePaths().then(() => runEnvCheck());
                }}
                className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
              >
                <ShieldCheck className="h-3.5 w-3.5" />
                {checkingEnv ? "体检中…" : "一键环境体检"}
              </button>
            </div>
          </div>

          {/* Collapsible Advanced Settings */}
          <div className="rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)]/50 px-3.5 py-2.5 space-y-3">
            <button
              type="button"
              onClick={() => setShowAdvanced((v) => !v)}
              className="flex w-full items-center justify-between text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              <span className="flex items-center gap-1.5">
                <Wrench className="h-3.5 w-3.5" />
                高级设置（自定义 Conda / venv Python 路径与推理设备）
              </span>
              {showAdvanced ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
            </button>

            {showAdvanced && (
              <div className="grid gap-3 pt-1 border-t border-[var(--border)]">
                <div className="space-y-1">
                  <label className="text-[11px] font-medium text-[var(--text-secondary)]">
                    自定义 Python 路径（可选，留空自动探测目录内 .venv / venv 或系统 PATH）
                  </label>
                  <div className="flex items-center gap-2">
                    <input
                      type="text"
                      value={pythonInput}
                      onChange={(e) => setPythonInput(e.target.value)}
                      onBlur={() => void handleSavePaths()}
                      placeholder="例如：C:\Users\你\miniconda3\envs\hp\python.exe"
                      className="flex-1 rounded-lg border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 py-1.5 font-mono text-xs text-[var(--text-primary)] placeholder:text-[var(--text-tertiary)] focus:border-[var(--accent)] focus:outline-none"
                    />
                    <button
                      type="button"
                      onClick={handleBrowsePython}
                      className="apple-btn-secondary rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                    >
                      选择 python.exe
                    </button>
                  </div>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <div className="text-[11px] font-medium text-[var(--text-secondary)]">
                      推理设备
                    </div>
                    <div className="text-[10px] text-[var(--text-tertiary)]">
                      默认自动优先 CUDA，无独显自动回落 CPU
                    </div>
                  </div>
                  <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] p-0.5 text-[11px]">
                    {[
                      { id: "auto", label: "自动" },
                      { id: "cuda", label: "CUDA 独显" },
                      { id: "cpu", label: "仅 CPU" },
                    ].map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => {
                          setDevice(opt.id);
                          void handleSavePaths(rootInput, pythonInput, opt.id);
                        }}
                        className={`rounded-lg px-2.5 py-1 font-medium transition cursor-pointer ${
                          device === opt.id
                            ? "bg-[var(--accent)] text-white shadow-sm"
                            : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            )}
          </div>

          {/* Env Check Results */}
          {envCheck && (
            <div className="rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] p-3.5 space-y-2">
              <div className="flex items-center justify-between">
                <span className="text-xs font-semibold text-[var(--text-primary)]">
                  环境体检结果
                </span>
                <span
                  className={`text-[11px] font-semibold ${
                    envCheck.ready
                      ? "text-emerald-600 dark:text-emerald-400"
                      : "text-amber-600 dark:text-amber-400"
                  }`}
                >
                  {envCheck.ready
                    ? envCheck.cudaAvailable
                      ? "全部就绪（CUDA 加速可用）"
                      : "全部就绪（CPU 推理模式）"
                    : "存在待补齐项"}
                </span>
              </div>
              <div className="space-y-1.5">
                {envCheck.items.map((item) => (
                  <div
                    key={item.id}
                    className="flex flex-col gap-1 rounded-lg border border-[var(--border)] bg-[var(--bg-subtle)]/70 px-3 py-2"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-2 text-xs font-medium text-[var(--text-primary)]">
                        {item.ok ? (
                          <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
                        ) : (
                          <XCircle className="h-3.5 w-3.5 shrink-0 text-rose-500" />
                        )}
                        <span>{item.label}</span>
                      </div>
                      <span className="text-[11px] text-[var(--text-secondary)] text-right">
                        {item.detail}
                      </span>
                    </div>
                    {!item.ok && item.hintCommand && (
                      <div className="ml-5 flex items-center justify-between gap-2 rounded-md border border-[var(--border)] bg-[var(--bg-elevated)] px-2 py-1 font-mono text-[10px] text-[var(--text-secondary)]">
                        <span className="truncate flex items-center gap-1">
                          <Terminal className="h-3 w-3 shrink-0 opacity-70" />
                          {item.hintCommand}
                        </span>
                        <button
                          type="button"
                          onClick={() => handleCopyCommand(item.hintCommand!)}
                          className="shrink-0 text-[10px] font-sans font-medium text-[var(--accent-text)] hover:underline cursor-pointer"
                        >
                          {copiedCmd === item.hintCommand ? "已复制" : "复制命令"}
                        </button>
                      </div>
                    )}
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Action Bar: Test Connection, Offline Replay, Restart */}
          <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                disabled={busyAction !== null || !rootInput.trim()}
                onClick={handleTestConnection}
                className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                {busyAction === "test" ? "正在启动…" : "测试连接 / 预热模型"}
              </button>
              <button
                type="button"
                disabled={busyAction !== null || !rootInput.trim()}
                onClick={handleReplayTest}
                className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <FileSearch className="h-3.5 w-3.5" />
                {busyAction === "replay" ? "正在回放…" : "离线回放 Power.log 测试"}
              </button>
              {(hpState?.running ||
                hpState?.phase === "error" ||
                Boolean(hpState?.lastError)) && (
                <button
                  type="button"
                  disabled={busyAction !== null}
                  onClick={handleRestart}
                  className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  {hpState?.running ? "重启引擎" : "手动重试启动"}
                </button>
              )}
            </div>
            <div className="text-[11px] text-[var(--text-tertiary)]">
              当前状态：{hpState?.footer || "未启动"}
            </div>
          </div>
        </div>

        {/* Live / Offline Replay Preview Box */}
        {hpState && (hpState.running || hpState.responseKind !== "none") && (
          <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg-subtle)]/80 p-4 space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-xs font-bold text-[var(--text-primary)]">
                <span
                  className={`h-2 w-2 rounded-full ${
                    hpState.dotColor === "emerald"
                      ? "bg-emerald-500"
                      : hpState.dotColor === "rose"
                        ? "bg-rose-500"
                        : "bg-amber-400"
                  }`}
                />
                <span>{hpState.title} · 实时 / 回放状态预览</span>
              </div>
              <span className={`text-xs font-semibold ${winrateToneCls}`}>
                {hpState.winrate.text}
              </span>
            </div>

            <div className="rounded-lg border border-[var(--border)] bg-[var(--bg-elevated)] px-3 py-1.5 text-xs text-[var(--text-secondary)]">
              {hpState.posteriorText}
            </div>

            {hpState.lethalBanner && (
              <div className="flex items-center gap-1.5 rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-bold text-white">
                <Zap className="h-3.5 w-3.5" />
                {hpState.lethalBanner}
              </div>
            )}

            {hpState.responseKind === "advise" && hpState.advise && (
              <div className="rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] p-3 text-xs space-y-1.5">
                {hpState.advise.metaLine && (
                  <div className="text-[11px] text-[var(--text-tertiary)]">
                    {hpState.advise.metaLine}
                  </div>
                )}
                {hpState.advise.nextStep && (
                  <div className="font-bold text-emerald-600 dark:text-emerald-300">
                    ▶ {hpState.advise.nextStep}
                  </div>
                )}
                {hpState.advise.followUps.length > 0 && (
                  <div className="space-y-0.5 text-[11px] text-[var(--text-secondary)] pl-2">
                    {hpState.advise.followUps.map((f) => (
                      <div key={f.index}>
                        {f.index}. {f.text}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}

            <div className="text-[11px] text-[var(--text-tertiary)]">{hpState.footer}</div>
          </div>
        )}
      </section>
    </div>
  );
};
