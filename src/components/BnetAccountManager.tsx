import React, { useCallback, useEffect, useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Copy,
  Edit3,
  Eye,
  EyeOff,
  FolderSearch,
  Globe,
  LogIn,
  Play,
  Plus,
  RefreshCw,
  Save,
  Settings2,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  UserCheck,
  UserPlus,
  Users,
  X,
} from "lucide-react";
import { api, events } from "../lib/tauri";
import type {
  AppSettings,
  BnetAccount,
  BnetPathDetectResult,
  BnetStatusSnapshot,
} from "../types/tracker";

interface Props {
  settings: AppSettings | null;
  hearthstoneRunning: boolean;
  inGame: boolean;
  onSettingsChanged: (s: AppSettings) => void;
}

const MAX_BNET_ACCOUNTS = 2;

const REGION_OPTIONS: { code: string; label: string; badgeClass: string }[] = [
  {
    code: "CN",
    label: "国服 CN",
    badgeClass: "border-rose-500/35 bg-rose-500/12 text-rose-700 dark:text-rose-300",
  },
  {
    code: "US",
    label: "美服 US",
    badgeClass: "border-sky-500/35 bg-sky-500/12 text-sky-700 dark:text-sky-300",
  },
  {
    code: "EU",
    label: "欧服 EU",
    badgeClass: "border-indigo-500/35 bg-indigo-500/12 text-indigo-700 dark:text-indigo-300",
  },
  {
    code: "KR",
    label: "亚服 KR",
    badgeClass: "border-emerald-500/35 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300",
  },
  {
    code: "TW",
    label: "台服 TW",
    badgeClass: "border-amber-500/35 bg-amber-500/12 text-amber-700 dark:text-amber-300",
  },
];

function regionMeta(region?: string | null): { label: string; badgeClass: string } {
  const up = (region || "").trim().toUpperCase();
  const hit = REGION_OPTIONS.find((r) => r.code === up);
  if (hit) return hit;
  if (up) {
    return {
      label: up,
      badgeClass: "border-[var(--border-strong)] bg-[var(--bg-subtle)] text-[var(--text-secondary)]",
    };
  }
  return {
    label: "默认区服",
    badgeClass: "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-tertiary)]",
  };
}

function maskEmailAddress(email: string, masked: boolean): string {
  const trimmed = email.trim();
  if (!masked || !trimmed) return trimmed;
  const atIdx = trimmed.indexOf("@");
  if (atIdx > 0) {
    const local = trimmed.slice(0, atIdx);
    const domain = trimmed.slice(atIdx);
    if (local.length <= 2) {
      return `${local[0] ?? "*"}***${domain}`;
    }
    return `${local.slice(0, 2)}***${domain}`;
  }
  if (trimmed.length <= 3) return `${trimmed[0] ?? "*"}***`;
  return `${trimmed.slice(0, 2)}***${trimmed.slice(-1)}`;
}

function defaultDisplayName(_email?: string | null, existingCount = 0): string {
  return `账号 ${Math.max(0, existingCount) + 1}`;
}

function formatAccountDisplayName(
  acc: { displayName: string; accountEmail: string },
  masked: boolean
): string {
  const name = (acc.displayName || "").trim();
  if (!masked || !name) return name;
  const email = (acc.accountEmail || "").trim();
  const atIdx = email.indexOf("@");
  const local = atIdx > 0 ? email.slice(0, atIdx) : email;
  if (!local) return name;
  const lowerName = name.toLowerCase();
  const lowerEmail = email.toLowerCase();
  const lowerLocal = local.toLowerCase();
  // Legacy accounts may have stored the full email or email local-part as default displayName;
  // mask it consistently whenever privacy masking is enabled so email cannot be reconstructed.
  if (lowerName === lowerEmail || lowerName === lowerLocal) {
    return maskEmailAddress(name, true);
  }
  if (lowerLocal.length >= 3 && lowerName.includes(lowerLocal)) {
    const idx = lowerName.indexOf(lowerLocal);
    const maskedPart = maskEmailAddress(local, true);
    return `${name.slice(0, idx)}${maskedPart}${name.slice(idx + local.length)}`;
  }
  return name;
}

function formatSwitchTime(tsSec?: number | null): string {
  if (!tsSec) return "尚未切换";
  const nowSec = Math.floor(Date.now() / 1000);
  const diff = Math.max(0, nowSec - tsSec);
  if (diff < 60) return "刚刚";
  if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
  const d = new Date(tsSec * 1000);
  const yyyy = d.getFullYear();
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  const hh = String(d.getHours()).padStart(2, "0");
  const mi = String(d.getMinutes()).padStart(2, "0");
  return `${yyyy}-${mm}-${dd} ${hh}:${mi}`;
}

function pathSourceLabel(source?: string): string {
  switch (source) {
    case "custom":
      return "手动配置";
    case "running":
      return "运行中进程";
    case "registry":
      return "系统注册表";
    case "config":
      return "战网配置";
    case "default":
      return "默认安装目录";
    default:
      return "未检测到";
  }
}

type PendingHsAction =
  | { kind: "switch"; account: BnetAccount }
  | { kind: "login_new" };

export const BnetAccountManager: React.FC<Props> = ({
  settings,
  hearthstoneRunning,
  inGame,
  onSettingsChanged,
}) => {
  const [status, setStatus] = useState<BnetStatusSnapshot | null>(null);
  const [accounts, setAccounts] = useState<BnetAccount[]>([]);
  const [loading, setLoading] = useState(true);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [notice, setNotice] = useState<{
    tone: "success" | "info" | "error";
    text: string;
    isAdminError?: boolean;
  } | null>(null);

  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [showPathSettings, setShowPathSettings] = useState(false);
  const [pathDraft, setPathDraft] = useState(settings?.bnetExePath ?? "");
  const [pathDetectPreview, setPathDetectPreview] = useState<BnetPathDetectResult | null>(null);
  const [detectingPath, setDetectingPath] = useState(false);

  // Modals
  const [saveModalOpen, setSaveModalOpen] = useState(false);
  const [saveName, setSaveName] = useState("");
  const [saveRemark, setSaveRemark] = useState("");
  const [saveCloseBnet, setSaveCloseBnet] = useState(true);

  const [loginNewModalOpen, setLoginNewModalOpen] = useState(false);
  const [editingAccount, setEditingAccount] = useState<BnetAccount | null>(null);
  const [editName, setEditName] = useState("");
  const [editRemark, setEditRemark] = useState("");
  const [editRegion, setEditRegion] = useState("");

  const [deletingAccount, setDeletingAccount] = useState<BnetAccount | null>(null);
  const [pendingHsConfirm, setPendingHsConfirm] = useState<PendingHsAction | null>(null);

  const maskEmail = settings?.bnetMaskEmail ?? true;
  const syncRegion = settings?.bnetSyncRegion ?? true;
  const effectiveHsRunning = hearthstoneRunning || Boolean(status?.hearthstoneRunning);
  const effectiveInGame = inGame || Boolean(status?.inGame);

  useEffect(() => {
    setPathDraft(settings?.bnetExePath ?? "");
  }, [settings?.bnetExePath]);

  const refreshAll = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const [st, list] = await Promise.all([api.getBnetStatus(), api.listBnetAccounts()]);
      setStatus(st);
      setAccounts(list);
    } catch (e) {
      setNotice({ tone: "error", text: `读取战网状态失败：${String(e)}` });
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refreshAll(false);
    const unlisten = events.onBnetAccountsUpdated(() => {
      void refreshAll(true);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [refreshAll]);

  const updateSettingsPatch = async (patch: Partial<AppSettings>) => {
    const saved = await api.patchSettings(patch);
    onSettingsChanged(saved);
    return saved;
  };

  const handleToggleMaskEmail = async () => {
    try {
      await updateSettingsPatch({ bnetMaskEmail: !maskEmail });
    } catch (e) {
      setNotice({ tone: "error", text: `保存脱敏设置失败：${String(e)}` });
    }
  };

  const handleToggleSyncRegion = async () => {
    try {
      await updateSettingsPatch({ bnetSyncRegion: !syncRegion });
    } catch (e) {
      setNotice({ tone: "error", text: `保存区服同步设置失败：${String(e)}` });
    }
  };

  const handleDetectPath = async () => {
    setDetectingPath(true);
    try {
      const res = await api.detectBnetPath(pathDraft.trim() ? pathDraft.trim() : null);
      setPathDetectPreview(res);
      if (res.found && res.resolvedPath) {
        setPathDraft(res.resolvedPath);
      }
    } catch (e) {
      setNotice({ tone: "error", text: `探测路径失败：${String(e)}` });
    } finally {
      setDetectingPath(false);
    }
  };

  const handleSaveCustomPath = async () => {
    setBusyAction("save-path");
    try {
      await updateSettingsPatch({ bnetExePath: pathDraft.trim() });
      setPathDetectPreview(null);
      setNotice({ tone: "success", text: "战网客户端路径设置已保存" });
      await refreshAll(true);
    } catch (e) {
      setNotice({ tone: "error", text: `保存路径失败：${String(e)}` });
    } finally {
      setBusyAction(null);
    }
  };

  const openSaveCurrentModal = () => {
    const matched = accounts.find((a) => a.id === status?.matchedAccountId);
    setSaveName(
      matched?.displayName ||
        defaultDisplayName(status?.liveState.currentEmail, accounts.length)
    );
    setSaveRemark(matched?.remark || "");
    setSaveCloseBnet(!effectiveInGame);
    setSaveModalOpen(true);
  };

  const handleConfirmSaveCurrent = async () => {
    setBusyAction("save-current");
    setNotice(null);
    try {
      const saved = await api.saveCurrentBnetAccount({
        displayName: saveName.trim() || null,
        remark: saveRemark.trim() || null,
        closeBnetFirst: saveCloseBnet,
      });
      setSaveModalOpen(false);
      setNotice({
        tone: "success",
        text: `已保存战网账号「${formatAccountDisplayName(saved, maskEmail)}」（${regionMeta(saved.region).label}）`,
      });
      await refreshAll(true);
    } catch (e) {
      const errText = String(e);
      setNotice({
        tone: "error",
        text: errText,
        isAdminError: errText.includes("权限不足") || errText.includes("管理员"),
      });
    } finally {
      setBusyAction(null);
    }
  };

  const executeSwitchAccount = async (account: BnetAccount, forceIfHsRunning: boolean) => {
    setBusyAction(`switch:${account.id}`);
    setNotice(null);
    try {
      const res = await api.switchBnetAccount(account.id, forceIfHsRunning);
      setPendingHsConfirm(null);
      const safeLabel = formatAccountDisplayName(account, maskEmail);
      const noticeText = res.alreadyCurrent
        ? `已是当前账号「${safeLabel}」，已为你直接启动战网`
        : `已切换至「${safeLabel}」并正在启动战网`;
      setNotice({
        tone: res.alreadyCurrent ? "info" : "success",
        text: noticeText,
      });
      await refreshAll(true);
    } catch (e) {
      const errText = String(e);
      if (errText.includes("HEARTHSTONE_RUNNING:")) {
        setPendingHsConfirm({ kind: "switch", account });
      } else {
        setNotice({
          tone: "error",
          text: errText,
          isAdminError: errText.includes("权限不足") || errText.includes("管理员"),
        });
      }
    } finally {
      setBusyAction(null);
    }
  };

  const handleRequestSwitch = (account: BnetAccount) => {
    if (busyAction) return;
    if (effectiveHsRunning || effectiveInGame) {
      setPendingHsConfirm({ kind: "switch", account });
      return;
    }
    void executeSwitchAccount(account, false);
  };

  const executeLoginNew = async (forceIfHsRunning: boolean) => {
    setBusyAction("login-new");
    setNotice(null);
    try {
      const res = await api.loginNewBnetAccount(forceIfHsRunning);
      setLoginNewModalOpen(false);
      setPendingHsConfirm(null);
      setNotice({ tone: "success", text: res.message });
      await refreshAll(true);
    } catch (e) {
      const errText = String(e);
      if (errText.includes("HEARTHSTONE_RUNNING:")) {
        setLoginNewModalOpen(false);
        setPendingHsConfirm({ kind: "login_new" });
      } else {
        setNotice({
          tone: "error",
          text: errText,
          isAdminError: errText.includes("权限不足") || errText.includes("管理员"),
        });
      }
    } finally {
      setBusyAction(null);
    }
  };

  const handleConfirmLoginNewModal = () => {
    if (effectiveHsRunning || effectiveInGame) {
      setLoginNewModalOpen(false);
      setPendingHsConfirm({ kind: "login_new" });
      return;
    }
    void executeLoginNew(false);
  };

  const handleOpenEdit = (acc: BnetAccount) => {
    setEditingAccount(acc);
    setEditName(acc.displayName);
    setEditRemark(acc.remark ?? "");
    setEditRegion(acc.region || "");
  };

  const handleConfirmEdit = async () => {
    if (!editingAccount || !editName.trim()) return;
    setBusyAction("edit");
    setNotice(null);
    try {
      const updated = await api.updateBnetAccount(
        editingAccount.id,
        editName.trim(),
        editRemark.trim() || null,
        editRegion
      );
      setEditingAccount(null);
      setNotice({
        tone: "success",
        text: `已更新账号「${formatAccountDisplayName(updated, maskEmail)}」`,
      });
      await refreshAll(true);
    } catch (e) {
      setNotice({ tone: "error", text: String(e) });
    } finally {
      setBusyAction(null);
    }
  };

  const handleConfirmDelete = async () => {
    if (!deletingAccount) return;
    setBusyAction("delete");
    setNotice(null);
    try {
      const name = formatAccountDisplayName(deletingAccount, maskEmail);
      await api.deleteBnetAccount(deletingAccount.id);
      setDeletingAccount(null);
      setNotice({ tone: "info", text: `已从列表移除「${name}」（不影响战网本地登录凭证）` });
      await refreshAll(true);
    } catch (e) {
      setNotice({ tone: "error", text: String(e) });
    } finally {
      setBusyAction(null);
    }
  };

  const handleLaunchBnet = async () => {
    setBusyAction("launch");
    setNotice(null);
    try {
      await api.launchBnetClient();
      setNotice({ tone: "success", text: "已启动战网客户端" });
      window.setTimeout(() => void refreshAll(true), 1200);
    } catch (e) {
      setNotice({ tone: "error", text: String(e) });
    } finally {
      setBusyAction(null);
    }
  };

  const handleCopyEmail = async (acc: BnetAccount) => {
    try {
      await api.copyToClipboard(acc.accountEmail);
      setCopiedId(acc.id);
      window.setTimeout(() => {
        setCopiedId((cur) => (cur === acc.id ? null : cur));
      }, 1500);
    } catch (e) {
      setNotice({ tone: "error", text: `复制邮箱失败：${String(e)}` });
    }
  };

  const liveEmail = status?.liveState.currentEmail ?? null;
  const liveRegion = status?.liveState.currentRegion?.region ?? "";
  const isAccountLimitReached = accounts.length >= MAX_BNET_ACCOUNTS;
  const isCurrentMatched = Boolean(status?.matchedAccountId);
  const canSaveCurrent = !isAccountLimitReached || isCurrentMatched;
  const isCurrentUnsaved = Boolean(liveEmail && !isCurrentMatched);
  const pathDirty = pathDraft.trim() !== (settings?.bnetExePath ?? "").trim();

  return (
    <div className="mx-auto max-w-5xl space-y-5 pb-8">
      {/* 1. Header & Core Action Bar */}
      <div className="flex flex-wrap items-end justify-between gap-3 border-b border-[var(--border)] pb-3">
        <div>
          <h1 className="text-lg font-bold tracking-tight text-[var(--text-primary)]">
            战网账号切换
          </h1>
          <p className="mt-0.5 text-xs text-[var(--text-secondary)]">
            基于战网原生「保持登录状态」机制，纯本地切换，不保存密码、不读取游戏内存
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={Boolean(busyAction) || !canSaveCurrent}
            title={
              !canSaveCurrent
                ? `为防滥用，最多仅支持保存 ${MAX_BNET_ACCOUNTS} 个账号，请先删除一个已有账号`
                : isCurrentMatched
                  ? "更新当前活跃账号信息"
                  : "保存当前战网登录账号"
            }
            onClick={openSaveCurrentModal}
            className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold shadow-sm disabled:opacity-50 disabled:cursor-not-allowed"
          >
            <Plus className="h-3.5 w-3.5" />
            {isCurrentMatched ? "更新当前账号" : "保存当前账号"}
          </button>
          <button
            type="button"
            disabled={Boolean(busyAction)}
            onClick={() => setLoginNewModalOpen(true)}
            className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium disabled:opacity-50"
          >
            <UserPlus className="h-3.5 w-3.5" />
            登录新账号
          </button>
          <button
            type="button"
            onClick={handleToggleMaskEmail}
            title={maskEmail ? "当前已脱敏显示邮箱，点击显示明文" : "点击开启邮箱脱敏（防录屏/直播泄露）"}
            className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium"
          >
            {maskEmail ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
            {maskEmail ? "已脱敏" : "明文"}
          </button>
          <button
            type="button"
            disabled={loading}
            onClick={() => void refreshAll(false)}
            title="刷新战网状态"
            className="apple-btn-secondary rounded-xl p-2 disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </div>

      {/* Feedback Banner */}
      {notice && (
        <div
          className={`flex items-start justify-between gap-3 rounded-2xl border px-4 py-3 text-xs ${
            notice.tone === "error"
              ? "border-rose-500/35 bg-rose-500/10 text-rose-700 dark:text-rose-200"
              : notice.tone === "success"
                ? "border-emerald-500/35 bg-emerald-500/10 text-emerald-700 dark:text-emerald-200"
                : "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
          }`}
        >
          <div className="flex items-start gap-2.5 min-w-0">
            {notice.tone === "error" ? (
              <ShieldAlert className="h-4 w-4 shrink-0 mt-0.5 text-rose-500" />
            ) : (
              <CheckCircle2 className="h-4 w-4 shrink-0 mt-0.5 text-emerald-500" />
            )}
            <div className="space-y-1 min-w-0">
              <div className="leading-relaxed break-words">{notice.text}</div>
              {notice.isAdminError && (
                <div className="text-[11px] opacity-85">
                  排查建议：右键点击桌面右下角任务栏托盘中的「战网」图标 → 选择「退出」，确认彻底关闭后再点一次切换即可。
                </div>
              )}
            </div>
          </div>
          <button
            type="button"
            onClick={() => setNotice(null)}
            className="shrink-0 rounded p-0.5 opacity-70 hover:opacity-100"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      {/* 2. Live Battle.net Status Overview Card */}
      <section className="apple-card rounded-2xl overflow-hidden">
        <div className="grid grid-cols-1 divide-y divide-[var(--border)] md:grid-cols-3 md:divide-y-0 md:divide-x">
          {/* Status 1: Client process */}
          <div className="p-4 flex items-center justify-between gap-3">
            <div className="space-y-1 min-w-0">
              <div className="text-[11px] text-[var(--text-secondary)]">战网客户端状态</div>
              <div className="flex items-center gap-2">
                <span
                  className={`h-2 w-2 rounded-full ${
                    status?.bnetRunning ? "bg-emerald-500" : "bg-zinc-400"
                  }`}
                />
                <span className="text-sm font-semibold text-[var(--text-primary)]">
                  {status?.bnetRunning ? "运行中" : "未运行"}
                </span>
                {effectiveInGame ? (
                  <span className="rounded-full border border-amber-500/35 bg-amber-500/12 px-2 py-0.5 text-[10px] font-medium text-amber-700 dark:text-amber-300">
                    炉石对局中
                  </span>
                ) : effectiveHsRunning ? (
                  <span className="rounded-full border border-sky-500/30 bg-sky-500/12 px-2 py-0.5 text-[10px] font-medium text-sky-700 dark:text-sky-300">
                    炉石运行中
                  </span>
                ) : null}
              </div>
            </div>
            {!status?.bnetRunning && status?.pathDetect.found && (
              <button
                type="button"
                disabled={Boolean(busyAction)}
                onClick={handleLaunchBnet}
                className="apple-btn-secondary inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-[11px] font-medium shrink-0 disabled:opacity-50"
              >
                <Play className="h-3 w-3" />
                启动战网
              </button>
            )}
          </div>

          {/* Status 2: Active config account */}
          <div className="p-4 flex items-center justify-between gap-3">
            <div className="space-y-1 min-w-0">
              <div className="text-[11px] text-[var(--text-secondary)]">当前配置活跃账号</div>
              {liveEmail ? (
                <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                  <span className="truncate text-xs font-semibold font-mono text-[var(--text-primary)] max-w-[175px]">
                    {maskEmailAddress(liveEmail, maskEmail)}
                  </span>
                  {liveRegion && (
                    <span
                      className={`rounded-md border px-1.5 py-0.5 text-[10px] font-semibold ${regionMeta(liveRegion).badgeClass}`}
                    >
                      {regionMeta(liveRegion).label}
                    </span>
                  )}
                </div>
              ) : (
                <div className="text-xs text-[var(--text-tertiary)]">
                  {status?.liveState.configExists ? "当前未记录自动登录账号" : "未找到 Battle.net.config"}
                </div>
              )}
            </div>
            {isCurrentUnsaved && canSaveCurrent && (
              <button
                type="button"
                disabled={Boolean(busyAction)}
                onClick={openSaveCurrentModal}
                className="apple-btn-primary rounded-xl px-2.5 py-1.5 text-[11px] font-semibold shrink-0 disabled:opacity-50"
              >
                立即保存
              </button>
            )}
            {isCurrentUnsaved && !canSaveCurrent && (
              <span className="shrink-0 rounded-lg border border-[var(--border)] bg-[var(--bg-subtle)] px-2 py-1 text-[10px] text-[var(--text-tertiary)]">
                已达 {MAX_BNET_ACCOUNTS} 个上限
              </span>
            )}
          </div>

          {/* Status 3: Install path + collapsible settings trigger */}
          <div className="p-4 flex items-center justify-between gap-3">
            <div className="space-y-1 min-w-0">
              <div className="flex items-center gap-1.5 text-[11px] text-[var(--text-secondary)]">
                <span>战网安装路径</span>
                <span className="rounded bg-[var(--bg-subtle)] border border-[var(--border)] px-1.5 py-0.2 text-[10px] text-[var(--text-tertiary)]">
                  {pathSourceLabel(status?.pathDetect.source)}
                </span>
              </div>
              <div
                title={status?.pathDetect.resolvedPath || "未检测到 Battle.net.exe"}
                className={`truncate text-xs font-mono ${
                  status?.pathDetect.found
                    ? "text-[var(--text-primary)]"
                    : "text-amber-600 dark:text-amber-400"
                }`}
              >
                {status?.pathDetect.resolvedPath || "未检测到 Battle.net.exe，请手动配置"}
              </div>
            </div>
            <button
              type="button"
              onClick={() => setShowPathSettings((v) => !v)}
              className="apple-btn-secondary inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-[11px] font-medium shrink-0"
            >
              <Settings2 className="h-3 w-3" />
              设置
              {showPathSettings ? (
                <ChevronUp className="h-3 w-3" />
              ) : (
                <ChevronDown className="h-3 w-3" />
              )}
            </button>
          </div>
        </div>

        {/* Collapsible Path & Region Sync Settings */}
        {showPathSettings && (
          <div className="border-t border-[var(--border)] bg-[var(--bg-subtle)] px-4 py-3.5 space-y-3">
            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-xs">
                <span className="font-medium text-[var(--text-primary)]">
                  自定义 Battle.net.exe 路径（留空自动探测）
                </span>
                <span className="text-[11px] text-[var(--text-tertiary)]">
                  支持环境变量或直接粘贴安装目录
                </span>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <input
                  value={pathDraft}
                  onChange={(e) => setPathDraft(e.target.value)}
                  placeholder="例如：C:\Program Files (x86)\Battle.net\Battle.net.exe"
                  className="apple-input flex-1 min-w-[240px] rounded-xl px-3 py-1.5 text-xs font-mono"
                />
                <button
                  type="button"
                  disabled={detectingPath}
                  onClick={handleDetectPath}
                  className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                >
                  <FolderSearch className="h-3.5 w-3.5" />
                  {detectingPath ? "探测中..." : "自动检测"}
                </button>
                <button
                  type="button"
                  disabled={!pathDirty || Boolean(busyAction)}
                  onClick={handleSaveCustomPath}
                  className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-semibold disabled:opacity-40"
                >
                  <Save className="h-3.5 w-3.5" />
                  保存路径
                </button>
              </div>
              {pathDetectPreview && (
                <div
                  className={`text-[11px] ${
                    pathDetectPreview.found
                      ? "text-emerald-600 dark:text-emerald-400"
                      : "text-amber-600 dark:text-amber-400"
                  }`}
                >
                  {pathDetectPreview.found
                    ? `探测成功（${pathSourceLabel(pathDetectPreview.source)}）：${pathDetectPreview.resolvedPath}`
                    : "未能在该路径或常见安装位置找到 Battle.net.exe"}
                </div>
              )}
            </div>

            <div className="flex items-center justify-between gap-4 border-t border-[var(--border)] pt-3">
              <div className="space-y-0.5">
                <div className="text-xs font-medium text-[var(--text-primary)]">
                  切换账号时同步切换区服（国服 / 国际服）
                </div>
                <div className="text-[11px] text-[var(--text-secondary)]">
                  开启后会自动把该账号保存的 LastLoginRegion / 服务器地址精准写回当前战网实例配置
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={syncRegion}
                onClick={handleToggleSyncRegion}
                className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors ${
                  syncRegion ? "bg-[var(--accent)]" : "bg-black/15 dark:bg-white/15"
                }`}
              >
                <span
                  className={`inline-block h-3.5 w-3.5 transform rounded-full bg-white shadow-sm transition-transform ${
                    syncRegion ? "translate-x-[18px]" : "translate-x-[3px]"
                  }`}
                />
              </button>
            </div>
          </div>
        )}
      </section>

      {/* 2.5 Personal-Use & Security Notice */}
      <div className="apple-subtle flex items-start gap-2.5 rounded-2xl border border-[var(--border)] px-4 py-3 text-[11px] leading-relaxed text-[var(--text-secondary)]">
        <ShieldCheck className="h-4 w-4 shrink-0 text-[var(--accent)] mt-0.5" />
        <p>
          <strong className="text-[var(--text-primary)]">安全与使用说明：</strong>
          本功能仅用于个人自有账号间的快捷切换，为防滥用最多仅支持保存{" "}
          <strong className="text-[var(--text-primary)]">{MAX_BNET_ACCOUNTS}</strong>{" "}
          个账号。其原理基于战网客户端原生的「保持登录状态」机制（并非本软件独有功能）；如果您的账号曾在他人设备上登录过，建议及时前往暴雪官网「账号安全」页面撤销所有设备登录并修改密码，以保障账号安全。
        </p>
      </div>

      {/* 3. Saved Accounts Grid or Empty State Guide */}
      {accounts.length === 0 ? (
        <div className="apple-card rounded-2xl p-8 text-center space-y-5">
          <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)]">
            <Users className="h-6 w-6" />
          </div>
          <div className="space-y-1">
            <h2 className="text-sm font-bold text-[var(--text-primary)]">
              还没有保存的战网账号
            </h2>
            <p className="text-xs text-[var(--text-secondary)]">
              按以下 3 步完成配置，即可在不同国服 / 国际服小号间一键无密码切换：
            </p>
          </div>
          <div className="mx-auto max-w-lg grid grid-cols-1 gap-2.5 text-left sm:grid-cols-3">
            <div className="apple-subtle rounded-xl p-3 space-y-1">
              <div className="text-[11px] font-bold text-[var(--accent-text)]">第 1 步</div>
              <div className="text-xs font-semibold text-[var(--text-primary)]">登录第一个账号</div>
              <p className="text-[11px] text-[var(--text-secondary)] leading-relaxed">
                在战网客户端正常登录并勾选 <strong>「保持登录状态」</strong>。
              </p>
            </div>
            <div className="apple-subtle rounded-xl p-3 space-y-1">
              <div className="text-[11px] font-bold text-[var(--accent-text)]">第 2 步</div>
              <div className="text-xs font-semibold text-[var(--text-primary)]">保存当前账号</div>
              <p className="text-[11px] text-[var(--text-secondary)] leading-relaxed">
                点击右上角 <strong>「保存当前账号」</strong> 记录该账号与区服信息。
              </p>
            </div>
            <div className="apple-subtle rounded-xl p-3 space-y-1">
              <div className="text-[11px] font-bold text-[var(--accent-text)]">第 3 步</div>
              <div className="text-xs font-semibold text-[var(--text-primary)]">登录并保存新号</div>
              <p className="text-[11px] text-[var(--text-secondary)] leading-relaxed">
                点 <strong>「登录新账号」</strong> 登录第二个号（同样勾选保持登录），再保存即可随时一键切换。
              </p>
            </div>
          </div>
          <div className="flex items-center justify-center gap-2.5 pt-1">
            <button
              type="button"
              disabled={Boolean(busyAction)}
              onClick={openSaveCurrentModal}
              className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold"
            >
              <Plus className="h-3.5 w-3.5" />
              立即保存当前账号
            </button>
          </div>
        </div>
      ) : (
        <div className="space-y-3">
          <div className="flex items-center justify-between px-1">
            <h2 className="text-xs font-semibold uppercase tracking-wider text-[var(--text-secondary)]">
              已保存账号 ({accounts.length} / {MAX_BNET_ACCOUNTS})
            </h2>
            <span className="text-[11px] text-[var(--text-tertiary)]">
              最多保存 {MAX_BNET_ACCOUNTS} 个账号（同邮箱的国服与国际服分别计数）
            </span>
          </div>

          <div className="grid grid-cols-1 gap-4 md:grid-cols-2 lg:grid-cols-3">
            {accounts.map((acc) => {
              const rMeta = regionMeta(acc.region);
              const isSwitchingThis = busyAction === `switch:${acc.id}`;
              return (
                <div
                  key={acc.id}
                  className={`flex flex-col justify-between rounded-2xl border p-4 transition-all space-y-4 ${
                    acc.isCurrent
                      ? "border-emerald-500/45 bg-[var(--bg-elevated)] shadow-[var(--shadow-hover)] ring-1 ring-emerald-500/20"
                      : "apple-card apple-card-hover"
                  }`}
                >
                  <div className="space-y-2.5">
                    {/* Top row: Display Name + Region + Current Pill */}
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0 space-y-1">
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span className="truncate text-sm font-bold text-[var(--text-primary)]">
                            {formatAccountDisplayName(acc, maskEmail)}
                          </span>
                        </div>
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span
                            className={`inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10px] font-semibold ${rMeta.badgeClass}`}
                          >
                            <Globe className="h-2.5 w-2.5" />
                            {rMeta.label}
                          </span>
                          {acc.isCurrent && (
                            <span className="inline-flex items-center gap-1 rounded-full border border-emerald-500/35 bg-emerald-500/15 px-2 py-0.5 text-[10px] font-semibold text-emerald-700 dark:text-emerald-300">
                              <UserCheck className="h-3 w-3" />
                              当前活跃
                            </span>
                          )}
                        </div>
                      </div>
                    </div>

                    {/* Email + Copy + Remark */}
                    <div className="apple-subtle rounded-xl px-2.5 py-2 space-y-1">
                      <div className="flex items-center justify-between gap-2">
                        <span className="truncate font-mono text-[11px] text-[var(--text-primary)]">
                          {maskEmailAddress(acc.accountEmail, maskEmail)}
                        </span>
                        <button
                          type="button"
                          onClick={() => void handleCopyEmail(acc)}
                          title="复制完整邮箱"
                          className="shrink-0 rounded-md p-1 text-[var(--text-tertiary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] transition"
                        >
                          {copiedId === acc.id ? (
                            <Check className="h-3 w-3 text-emerald-500" />
                          ) : (
                            <Copy className="h-3 w-3" />
                          )}
                        </button>
                      </div>
                      {acc.remark && (
                        <div className="text-[11px] text-[var(--text-secondary)] leading-snug break-words">
                          {acc.remark}
                        </div>
                      )}
                    </div>
                  </div>

                  {/* Footer: Last switched + Actions */}
                  <div className="space-y-2.5 pt-1 border-t border-[var(--border)]">
                    <div className="text-[10px] text-[var(--text-tertiary)]">
                      上次切换：{formatSwitchTime(acc.lastSwitchedAt)}
                    </div>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        disabled={Boolean(busyAction)}
                        onClick={() => handleRequestSwitch(acc)}
                        className={`flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-semibold transition disabled:opacity-45 ${
                          acc.isCurrent ? "apple-btn-secondary" : "apple-btn-primary shadow-xs"
                        }`}
                      >
                        {isSwitchingThis ? (
                          <>
                            <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                            切换中...
                          </>
                        ) : (
                          <>
                            <LogIn className="h-3.5 w-3.5" />
                            {acc.isCurrent ? "重新启动" : "切换此号"}
                          </>
                        )}
                      </button>
                      <button
                        type="button"
                        disabled={Boolean(busyAction)}
                        onClick={() => handleOpenEdit(acc)}
                        title="编辑昵称、备注与区服"
                        className="apple-btn-secondary rounded-xl p-1.5 disabled:opacity-40"
                      >
                        <Edit3 className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        disabled={Boolean(busyAction)}
                        onClick={() => setDeletingAccount(acc)}
                        title="从列表中删除"
                        className="rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] p-1.5 text-[var(--text-tertiary)] hover:border-rose-500/35 hover:bg-rose-500/12 hover:text-rose-500 disabled:opacity-40 transition"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* ==================== Modal 1: Save Current Account ==================== */}
      {saveModalOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm">
          <div className="apple-card w-full max-w-md rounded-2xl p-5 shadow-2xl space-y-4">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-bold text-[var(--text-primary)]">保存当前战网账号</h3>
              <button
                type="button"
                onClick={() => setSaveModalOpen(false)}
                className="rounded-lg p-1 text-[var(--text-tertiary)] hover:bg-[var(--bg-hover)]"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="space-y-3 text-xs">
              <div className="space-y-1">
                <label className="font-medium text-[var(--text-secondary)]">
                  账号昵称（用于卡片展示）
                </label>
                <input
                  value={saveName}
                  onChange={(e) => setSaveName(e.target.value)}
                  placeholder="例如：国服大号 / 亚服小号（留空默认取邮箱前缀）"
                  className="apple-input w-full rounded-xl px-3 py-2 text-xs"
                  autoFocus
                />
              </div>

              <div className="space-y-1">
                <label className="font-medium text-[var(--text-secondary)]">备注（可选）</label>
                <input
                  value={saveRemark}
                  onChange={(e) => setSaveRemark(e.target.value)}
                  placeholder="例如：标准传说 / 狂野低保"
                  className="apple-input w-full rounded-xl px-3 py-2 text-xs"
                />
              </div>

              <label className="apple-subtle flex items-start gap-2.5 rounded-xl p-3 cursor-pointer">
                <input
                  type="checkbox"
                  checked={saveCloseBnet}
                  onChange={(e) => setSaveCloseBnet(e.target.checked)}
                  className="mt-0.5 accent-[var(--accent)]"
                />
                <div className="space-y-0.5">
                  <div className="font-medium text-[var(--text-primary)]">
                    保存前自动优雅关闭战网（推荐）
                  </div>
                  <div className="text-[11px] text-[var(--text-secondary)] leading-relaxed">
                    让战网先将刚登录的最新账号写入 Battle.net.config，避免读到旧账号缓存。
                    {effectiveInGame && "（当前检测到炉石对局中，已默认取消勾选以免干扰对局）"}
                  </div>
                </div>
              </label>
            </div>

            <div className="flex items-center justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setSaveModalOpen(false)}
                className="apple-btn-secondary rounded-xl px-3.5 py-2 text-xs font-medium"
              >
                取消
              </button>
              <button
                type="button"
                disabled={busyAction === "save-current"}
                onClick={handleConfirmSaveCurrent}
                className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold disabled:opacity-50"
              >
                {busyAction === "save-current" ? (
                  <>
                    <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                    保存中...
                  </>
                ) : (
                  "确认保存"
                )}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ==================== Modal 2: Login New Account ==================== */}
      {loginNewModalOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm">
          <div className="apple-card w-full max-w-md rounded-2xl p-5 shadow-2xl space-y-4">
            <div className="flex items-start gap-3">
              <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-[var(--accent-soft)] text-[var(--accent)]">
                <UserPlus className="h-4 w-4" />
              </div>
              <div className="space-y-1">
                <h3 className="text-sm font-bold text-[var(--text-primary)]">登录新的战网账号</h3>
                <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                  将会自动关闭当前战网客户端、清空 <code>SavedAccountNames</code> 并清理战网登录页的 4 个浏览器缓存 Cookie 文件，然后重新启动战网进入干净登录界面。
                </p>
              </div>
            </div>

            <div className="apple-subtle rounded-xl p-3 text-[11px] text-[var(--text-secondary)] leading-relaxed">
              提示：在战网新登录框中输入账号密码时，请务必勾选 <strong>「保持登录状态」</strong>，登录成功后再回到本页面点击 <strong>「保存当前账号」</strong> 即可纳入一键切换列表。
            </div>

            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setLoginNewModalOpen(false)}
                className="apple-btn-secondary rounded-xl px-3.5 py-2 text-xs font-medium"
              >
                取消
              </button>
              <button
                type="button"
                disabled={busyAction === "login-new"}
                onClick={handleConfirmLoginNewModal}
                className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold disabled:opacity-50"
              >
                {busyAction === "login-new" ? (
                  <>
                    <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                    正在准备...
                  </>
                ) : (
                  "关闭战网并登录新号"
                )}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ==================== Modal 3: Edit Account ==================== */}
      {editingAccount && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm">
          <div className="apple-card w-full max-w-md rounded-2xl p-5 shadow-2xl space-y-4">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-bold text-[var(--text-primary)]">编辑账号信息</h3>
              <button
                type="button"
                onClick={() => setEditingAccount(null)}
                className="rounded-lg p-1 text-[var(--text-tertiary)] hover:bg-[var(--bg-hover)]"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="space-y-3 text-xs">
              <div className="apple-subtle rounded-xl px-3 py-2 font-mono text-[11px] text-[var(--text-secondary)]">
                账号：{maskEmailAddress(editingAccount.accountEmail, maskEmail)}
              </div>
              <div className="space-y-1">
                <label className="font-medium text-[var(--text-secondary)]">账号昵称</label>
                <input
                  value={editName}
                  onChange={(e) => setEditName(e.target.value)}
                  className="apple-input w-full rounded-xl px-3 py-2 text-xs"
                  autoFocus
                />
              </div>
              <div className="space-y-1">
                <label className="font-medium text-[var(--text-secondary)]">备注（可选）</label>
                <input
                  value={editRemark}
                  onChange={(e) => setEditRemark(e.target.value)}
                  placeholder="例如：标准传说 / 狂野娱乐号"
                  className="apple-input w-full rounded-xl px-3 py-2 text-xs"
                />
              </div>
              <div className="space-y-1">
                <label className="font-medium text-[var(--text-secondary)]">区服标签</label>
                <select
                  value={editRegion}
                  onChange={(e) => setEditRegion(e.target.value)}
                  className="apple-input w-full rounded-xl px-3 py-2 text-xs"
                >
                  <option value="">默认 / 不指定区服</option>
                  {REGION_OPTIONS.map((r) => (
                    <option key={r.code} value={r.code}>
                      {r.label}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setEditingAccount(null)}
                className="apple-btn-secondary rounded-xl px-3.5 py-2 text-xs font-medium"
              >
                取消
              </button>
              <button
                type="button"
                disabled={!editName.trim() || busyAction === "edit"}
                onClick={handleConfirmEdit}
                className="apple-btn-primary rounded-xl px-4 py-2 text-xs font-semibold disabled:opacity-40"
              >
                保存修改
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ==================== Modal 4: Delete Confirmation ==================== */}
      {deletingAccount && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm">
          <div className="apple-card w-full max-w-sm rounded-2xl p-5 shadow-2xl space-y-4">
            <div className="space-y-2">
              <h3 className="text-sm font-bold text-[var(--text-primary)]">
                删除「{formatAccountDisplayName(deletingAccount, maskEmail)}」？
              </h3>
              <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                确认后将从 HSBuddy 的切换列表中移除该记录。
              </p>
              <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-2.5 text-[11px] leading-relaxed text-amber-800 dark:text-amber-200">
                提示：从列表移除不会清除战网本地已授权的登录状态，如不再使用该设备，请在战网内主动点击「注销」或在暴雪官网撤销设备登录。
              </div>
            </div>
            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setDeletingAccount(null)}
                className="apple-btn-secondary rounded-xl px-3.5 py-2 text-xs font-medium"
              >
                取消
              </button>
              <button
                type="button"
                disabled={busyAction === "delete"}
                onClick={handleConfirmDelete}
                className="rounded-xl bg-rose-600 hover:bg-rose-500 px-4 py-2 text-xs font-semibold text-white transition disabled:opacity-50"
              >
                确认删除
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ==================== Modal 5: Hearthstone Running / In-Game Warning ==================== */}
      {pendingHsConfirm && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm">
          <div className="apple-card w-full max-w-md rounded-2xl p-5 shadow-2xl space-y-4 border-amber-500/40">
            <div className="flex items-start gap-3">
              <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-amber-500/15 text-amber-500">
                <AlertTriangle className="h-5 w-5" />
              </div>
              <div className="space-y-1">
                <h3 className="text-sm font-bold text-[var(--text-primary)]">
                  {effectiveInGame
                    ? "《炉石传说》当前正处于对局中"
                    : "检测到《炉石传说》正在运行"}
                </h3>
                <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                  {effectiveInGame
                    ? "此时重启战网不会强关炉石，但可能导致网络状态异常，建议等待本局结束后再切换账号。"
                    : "此时重启战网不会强关炉石客户端，若需切号登录炉石，建议先退出炉石后再切换。"}
                </p>
              </div>
            </div>

            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setPendingHsConfirm(null)}
                className="apple-btn-secondary rounded-xl px-3.5 py-2 text-xs font-medium"
              >
                暂不切换
              </button>
              <button
                type="button"
                disabled={Boolean(busyAction)}
                onClick={() => {
                  if (pendingHsConfirm.kind === "switch") {
                    void executeSwitchAccount(pendingHsConfirm.account, true);
                  } else {
                    void executeLoginNew(true);
                  }
                }}
                className="rounded-xl bg-amber-600 hover:bg-amber-500 px-4 py-2 text-xs font-semibold text-white transition disabled:opacity-50"
              >
                我已知晓，继续操作
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
