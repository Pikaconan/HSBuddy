import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { CheckCircle2, RotateCcw, Search, Sliders, X } from "lucide-react";
import { api } from "../lib/tauri";
import {
  countEnabledCounters,
  groupCounterDefinitions,
  matchesCounterQuery,
  normalizeDisabledCounters,
  setCategoryCountersEnabled,
  toggleCounterId,
} from "../lib/counters";
import type { AppSettings, CounterDefinition } from "../types/tracker";

interface CounterSettingsModalProps {
  settings: AppSettings | null;
  definitions: CounterDefinition[];
  onClose: () => void;
  onSettingsChanged: (s: AppSettings) => void;
}

export const CounterSettingsModal: React.FC<CounterSettingsModalProps> = ({
  settings,
  definitions,
  onClose,
  onSettingsChanged,
}) => {
  const [disabled, setDisabled] = useState<string[]>(() =>
    normalizeDisabledCounters(settings?.disabledCounters ?? [], definitions)
  );
  const [search, setSearch] = useState("");
  const [category, setCategory] = useState<string>("ALL");
  const [error, setError] = useState<string | null>(null);
  const seqRef = useRef(0);
  const pendingRef = useRef(0);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;

  useEffect(() => {
    if (pendingRef.current === 0) {
      setDisabled(normalizeDisabledCounters(settings?.disabledCounters ?? [], definitions));
    }
  }, [settings?.disabledCounters, definitions]);

  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  const persistDisabled = useCallback(
    async (next: string[]) => {
      const normalized = normalizeDisabledCounters(next, definitions);
      const seq = ++seqRef.current;
      pendingRef.current += 1;
      setDisabled(normalized);
      setError(null);
      try {
        const saved = await api.patchSettings({ disabledCounters: normalized });
        onSettingsChanged(saved);
        if (seq === seqRef.current) {
          setDisabled(normalizeDisabledCounters(saved.disabledCounters ?? [], definitions));
        }
      } catch (err) {
        if (seq === seqRef.current) {
          setError(`保存计数器开关失败：${String(err)}`);
          // Roll back to the latest authoritative settings, not a stale closure.
          setDisabled(
            normalizeDisabledCounters(
              settingsRef.current?.disabledCounters ?? [],
              definitions
            )
          );
        }
      } finally {
        pendingRef.current = Math.max(0, pendingRef.current - 1);
      }
    },
    [definitions, onSettingsChanged]
  );

  const showCounters = settings?.showCounters ?? true;

  const handleEnableMasterSwitch = async () => {
    setError(null);
    try {
      const saved = await api.patchSettings({ showCounters: true });
      onSettingsChanged(saved);
    } catch (err) {
      setError(`开启总开关失败：${String(err)}`);
    }
  };

  const groups = useMemo(() => groupCounterDefinitions(definitions), [definitions]);
  const enabledTotal = countEnabledCounters(definitions, disabled);
  const disabledSet = useMemo(() => new Set(disabled), [disabled]);

  const enabledIn = useCallback(
    (items: CounterDefinition[]) => items.filter((d) => !disabledSet.has(d.id)).length,
    [disabledSet]
  );

  const visibleGroups = useMemo(() => {
    const base =
      category === "ALL"
        ? groups
        : groups.filter((g) => g.key === category);
    return base
      .map((g) => ({
        ...g,
        definitions: g.definitions.filter((def) => matchesCounterQuery(def, search)),
      }))
      .filter((g) => g.definitions.length > 0);
  }, [category, groups, search]);

  const totalVisible = visibleGroups.reduce((sum, g) => sum + g.definitions.length, 0);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="apple-card flex max-h-[88vh] w-full max-w-3xl flex-col overflow-hidden rounded-2xl border border-[var(--border)] shadow-2xl">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 border-b border-[var(--border)] px-5 py-4">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-[var(--accent-soft)] text-[var(--accent)]">
              <Sliders className="h-4 w-4" />
            </div>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h2 className="text-sm font-bold text-[var(--text-primary)]">机制计数器开关</h2>
                <span className="rounded-md bg-[var(--accent-soft)] px-1.5 py-0.5 text-[10px] font-semibold text-[var(--accent-text)]">
                  已启用 {enabledTotal} / {definitions.length}
                </span>
              </div>
              <p className="mt-0.5 text-[11px] text-[var(--text-secondary)]">
                按需隐藏不需要的计数器，修改立即同步到局内回合计时浮窗
              </p>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={() => void persistDisabled([])}
              disabled={enabledTotal === definitions.length || definitions.length === 0}
              className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium disabled:opacity-40"
            >
              <RotateCcw className="h-3 w-3" />
              全部开启
            </button>
            <button
              type="button"
              onClick={() => void persistDisabled(definitions.map((d) => d.id))}
              disabled={enabledTotal === 0 || definitions.length === 0}
              className="apple-btn-secondary rounded-lg px-2.5 py-1 text-[11px] font-medium disabled:opacity-40"
            >
              全部关闭
            </button>
            <button
              type="button"
              onClick={onClose}
              title="关闭"
              className="inline-flex h-7 w-7 items-center justify-center rounded-lg text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Master switch warning */}
        {!showCounters && (
          <div className="mx-5 mt-3 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-amber-500/30 bg-amber-500/10 px-3.5 py-2.5 text-[11px] text-amber-700 dark:text-amber-200">
            <span>当前总开关已关闭，开启总开关后下方单项配置将在对局中生效</span>
            <button
              type="button"
              onClick={() => void handleEnableMasterSwitch()}
              className="apple-btn-primary inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-semibold"
            >
              <CheckCircle2 className="h-3 w-3" />
              立即开启总开关
            </button>
          </div>
        )}

        {error && (
          <div
            role="alert"
            className="mx-5 mt-3 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2 text-[11px] text-rose-700 dark:text-rose-200"
          >
            {error}
          </div>
        )}

        {/* Search + category filter */}
        <div className="space-y-2.5 px-5 pt-3">
          <label className="apple-input flex items-center gap-2 rounded-xl px-3 py-2 text-xs">
            <Search className="h-3.5 w-3.5 text-[var(--text-tertiary)]" />
            <input
              type="search"
              aria-label="搜索计数器"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="搜索名称、说明、分类或 ID"
              className="min-w-0 flex-1 bg-transparent outline-none"
            />
          </label>
          <div className="flex flex-wrap gap-1.5">
            <button
              type="button"
              onClick={() => setCategory("ALL")}
              className={`rounded-full border px-2.5 py-1 text-[11px] font-medium transition ${
                category === "ALL"
                  ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
                  : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              全部 ({enabledIn(definitions)}/{definitions.length})
            </button>
            {groups.map((group) => (
              <button
                key={group.key}
                type="button"
                onClick={() => setCategory(group.key)}
                className={`rounded-full border px-2.5 py-1 text-[11px] font-medium transition ${
                  category === group.key
                    ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
                    : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                {group.label} ({enabledIn(group.definitions)}/{group.definitions.length})
              </button>
            ))}
          </div>
        </div>

        {/* Counter list (fixed max height, 2 columns on md+) */}
        <div className="mt-3 min-h-0 flex-1 overflow-hidden px-5 pb-4">
          <div className="max-h-[55vh] space-y-3 overflow-y-auto pr-1">
            {definitions.length === 0 ? (
              <div className="rounded-xl border border-dashed border-[var(--border)] px-4 py-10 text-center text-xs text-[var(--text-tertiary)]">
                计数器目录加载失败或为空
              </div>
            ) : totalVisible === 0 ? (
              <div className="flex flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-[var(--border)] px-4 py-10 text-center text-xs text-[var(--text-tertiary)]">
                <span>没有匹配的计数器</span>
                {(search || category !== "ALL") && (
                  <button
                    type="button"
                    onClick={() => {
                      setSearch("");
                      setCategory("ALL");
                    }}
                    className="text-[var(--accent-text)] hover:underline"
                  >
                    清空筛选
                  </button>
                )}
              </div>
            ) : (
              visibleGroups.map((group) => {
                const allGroupDefs = definitions.filter((d) => d.category === group.key);
                const groupEnabled = enabledIn(allGroupDefs);
                return (
                  <div key={group.key}>
                    <div className="mb-1.5 flex items-center justify-between gap-2 px-0.5">
                      <div className="text-[11px] font-semibold text-[var(--text-secondary)]">
                        {group.label}
                        <span className="ml-1.5 font-normal text-[var(--text-tertiary)]">
                          {groupEnabled}/{allGroupDefs.length}
                        </span>
                      </div>
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() =>
                            void persistDisabled(
                              setCategoryCountersEnabled(
                                disabled,
                                allGroupDefs.map((d) => d.id),
                                true
                              )
                            )
                          }
                          disabled={groupEnabled === allGroupDefs.length}
                          className="rounded-md px-1.5 py-0.5 text-[10px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] disabled:opacity-35"
                        >
                          本组全开
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            void persistDisabled(
                              setCategoryCountersEnabled(
                                disabled,
                                allGroupDefs.map((d) => d.id),
                                false
                              )
                            )
                          }
                          disabled={groupEnabled === 0}
                          className="rounded-md px-1.5 py-0.5 text-[10px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] disabled:opacity-35"
                        >
                          本组全关
                        </button>
                      </div>
                    </div>
                    <div className="grid grid-cols-1 gap-2 md:grid-cols-2">
                      {group.definitions.map((def) => {
                        const enabled = !disabledSet.has(def.id);
                        return (
                          <button
                            key={def.id}
                            type="button"
                            role="switch"
                            aria-checked={enabled}
                            aria-label={`${def.label}（${def.id}）`}
                            onClick={() => void persistDisabled(toggleCounterId(disabled, def.id))}
                            className={`flex items-center justify-between gap-2 rounded-xl border px-2.5 py-2 text-left transition-colors cursor-pointer ${
                              enabled
                                ? "border-[var(--border)] bg-[var(--bg-elevated)] hover:border-[var(--border-strong)]"
                                : "border-[var(--border)] bg-[var(--bg-subtle)]/60 opacity-70 hover:opacity-90"
                            }`}
                          >
                            <div className="min-w-0">
                              <div className="flex items-center gap-1.5 min-w-0">
                                <span className="truncate text-[11px] font-semibold text-[var(--text-primary)]">
                                  {def.label}
                                </span>
                                <span className="shrink-0 rounded bg-[var(--bg-subtle)] px-1 py-0.5 font-mono text-[9px] text-[var(--text-tertiary)]">
                                  {def.id}
                                </span>
                              </div>
                              <div
                                className="mt-0.5 truncate text-[10px] text-[var(--text-secondary)]"
                                title={def.description}
                              >
                                {def.description}
                              </div>
                            </div>
                            <span
                              className={`relative inline-flex h-4 w-7 shrink-0 items-center rounded-full transition-colors ${
                                enabled ? "bg-[var(--accent)]" : "bg-black/15 dark:bg-white/15"
                              }`}
                            >
                              <span
                                className={`inline-block h-3 w-3 transform rounded-full bg-white shadow-sm transition-transform ${
                                  enabled ? "translate-x-3.5" : "translate-x-0.5"
                                }`}
                              />
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </div>

        {/* Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)] px-5 py-2.5 text-[11px] text-[var(--text-tertiary)]">
          <span>
            {category === "ALL"
              ? `共 ${definitions.length} 项 · 已启用 ${enabledTotal} 项`
              : `当前分类已启用 ${
                  enabledIn(definitions.filter((d) => d.category === category))
                } / ${definitions.filter((d) => d.category === category).length} 项`}
          </span>
          <span>关闭单项只隐藏浮窗显示，不影响日志解析与战绩记录</span>
        </div>
      </div>
    </div>
  );
};
