import { Check, Layers, Save, Trash2 } from "lucide-react";
import { useState } from "react";
import { api } from "../lib/tauri";
import type { AppSettings } from "../types/tracker";

type Action = Parameters<typeof api.manageOverlayProfile>[0];
const labels = { save: "保存", apply: "应用", replace: "覆盖", delete: "删除" };
const themes = { light: "浅色", dark: "深色", follow: "跟随主窗" };

export function OverlayProfiles({ settings, onChanged }: {
  settings: AppSettings;
  onChanged: (settings: AppSettings) => void;
}) {
  const profiles = settings.overlayProfiles ?? [];
  const [name, setName] = useState("");
  const [confirm, setConfirm] = useState<{ action: "delete" | "replace"; name: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<{ error: boolean; message: string } | null>(null);

  async function run(action: Action, target: string) {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      const saved = await api.manageOverlayProfile(action, target);
      onChanged(saved);
      if (action === "save") setName("");
      setConfirm(null);
      setNotice({ error: false, message: `已${labels[action]}「${target}」` });
    } catch {
      setNotice({ error: true, message: `${labels[action]}失败，请检查方案名称后重试` });
    } finally {
      setBusy(false);
    }
  }

  const duplicate = profiles.some((p) => p.name === name.trim());
  return (
    <div className="space-y-3 border-b border-[var(--border)] pb-4 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h4 className="flex items-center gap-1.5 font-semibold text-[var(--text-primary)]">
            <Layers className="h-4 w-4 text-[var(--accent)]" /> 浮窗方案
          </h4>
          <p className="mt-1 text-[11px] text-[var(--text-secondary)]">
            保存面板位置、外观和记牌功能开关。拖动布局后请先按 Esc 完成保存。
          </p>
        </div>
        <form className="flex gap-2" onSubmit={(e) => {
          e.preventDefault();
          if (name.trim() && !duplicate) void run("save", name.trim());
        }}>
          <input aria-label="浮窗方案名称" placeholder="方案名称，如 笔记本" maxLength={32}
            className="apple-input w-40 rounded-lg px-3 py-1.5" disabled={busy}
            value={name} onChange={(e) => { setName(e.target.value); setNotice(null); }} />
          <button disabled={busy || duplicate || !name.trim()}
            className="apple-btn-primary inline-flex items-center gap-1 rounded-lg px-3 py-1.5 disabled:opacity-40">
            <Save className="h-3.5 w-3.5" /> 保存当前
          </button>
        </form>
      </div>
      {profiles.map((p) => (
        <div key={p.name} className="apple-subtle flex flex-wrap items-center justify-between gap-2 rounded-xl px-3 py-2">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <strong className="break-all text-[var(--text-primary)]">{p.name}</strong>
            <span className="text-[11px] text-[var(--text-secondary)]">
              {themes[p.overlayTheme]} · 缩放 {Math.round(p.overlayScale * 100)}% · 不透明度 {Math.round(p.overlayOpacity * 100)}%
            </span>
          </div>
          {confirm?.name === p.name ? (
            <div className="flex items-center gap-3">
              <button type="button" disabled={busy} className="text-[var(--text-secondary)]" onClick={() => setConfirm(null)}>取消</button>
              <button type="button" disabled={busy} className="font-semibold text-rose-500"
                onClick={() => run(confirm.action, p.name)}>确认{labels[confirm.action]}</button>
            </div>
          ) : (
            <div className="flex items-center gap-3">
              <button type="button" disabled={busy} className="apple-btn-secondary rounded-lg px-3 py-1"
                onClick={() => run("apply", p.name)}>应用</button>
              <button type="button" disabled={busy} className="text-[var(--text-secondary)] hover:text-[var(--accent-text)]"
                onClick={() => setConfirm({ action: "replace", name: p.name })}>覆盖</button>
              <button type="button" disabled={busy} title={`删除方案 ${p.name}`} className="text-[var(--text-tertiary)] hover:text-rose-500"
                onClick={() => setConfirm({ action: "delete", name: p.name })}><Trash2 className="h-3.5 w-3.5" /></button>
            </div>
          )}
        </div>
      ))}
      {duplicate && <p className="text-[var(--text-secondary)]">名称已存在，可在对应方案上选择覆盖。</p>}
      {notice && <p role="status" className={notice.error ? "text-rose-500" : "flex items-center gap-1 text-[var(--accent-text)]"}>
        {!notice.error && <Check className="h-3.5 w-3.5" />}{notice.message}
      </p>}
    </div>
  );
}
