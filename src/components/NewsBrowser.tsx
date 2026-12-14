import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  ArrowLeft,
  BookOpen,
  CheckCircle2,
  Clock,
  ExternalLink,
  Globe,
  Moon,
  Newspaper,
  Power,
  RefreshCw,
  Search,
  X,
} from "lucide-react";
import { api, events } from "../lib/tauri";
import { normalizeThemeMode, resolveTheme, subscribeSystemTheme } from "../lib/theme";
import type {
  AppSettings,
  MetaActionToast,
  NewsBrowserStatus,
  NewsFeedSnapshot,
  NewsItem,
  NewsSourceId,
} from "../types/tracker";

type ViewMode = "list" | "article" | "web";

interface PersistedNewsSession {
  source: NewsSourceId;
  viewMode: ViewMode;
  readerUrl: string;
  readerTitle: string;
  feeds: Partial<Record<NewsSourceId, NewsFeedSnapshot>>;
}

const persistedNewsSession: PersistedNewsSession = {
  source: "blizzard",
  viewMode: "list",
  readerUrl: "",
  readerTitle: "",
  feeds: {},
};

export function resetPersistedNewsReader(): void {
  persistedNewsSession.viewMode = "list";
  persistedNewsSession.readerUrl = "";
  persistedNewsSession.readerTitle = "";
}

const SOURCE_TABS: {
  id: NewsSourceId;
  label: string;
  subtitle: string;
  url: string;
  badgeColor: string;
}[] = [
  {
    id: "blizzard",
    label: "国服官网",
    subtitle: "官方版本公告与补丁说明",
    url: "https://hs.blizzard.cn/news/",
    badgeColor: "text-sky-600 dark:text-sky-300 bg-sky-500/12 border-sky-500/25",
  },
  {
    id: "iyingdi",
    label: "旅法师营地",
    subtitle: "炉石传说社区资讯与攻略",
    url: "https://www.iyingdi.com/tz/tag/17",
    badgeColor: "text-amber-600 dark:text-amber-300 bg-amber-500/12 border-amber-500/25",
  },
  {
    id: "dashen",
    label: "网易大神",
    subtitle: "炉石传说板块长文推荐（6 篇）",
    url: "https://ds.163.com/square/5bed591cd545681d1421bd58",
    badgeColor: "text-rose-600 dark:text-rose-300 bg-rose-500/12 border-rose-500/25",
  },
];

function formatUpdatedAt(ts?: number): string {
  if (!ts) return "";
  const diffSec = Math.max(0, Math.floor(Date.now() / 1000) - ts);
  if (diffSec < 60) return "刚刚更新";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)} 分钟前更新`;
  const d = new Date(ts * 1000);
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  return `${hh}:${mm} 更新`;
}

function fetchModeLabel(mode?: string): string {
  switch (mode) {
    case "http":
      return "轻量直连 · 0 浏览器占用";
    case "cache":
      return "本地缓存";
    case "webview":
      return "页面提取";
    default:
      return "";
  }
}

interface Props {
  settings: AppSettings | null;
  onSettingsChanged: (next: AppSettings) => void;
}

export const NewsBrowser: React.FC<Props> = ({ settings, onSettingsChanged }) => {
  const webHostRef = useRef<HTMLDivElement | null>(null);
  const [source, setSource] = useState<NewsSourceId>(() => persistedNewsSession.source);
  const [viewMode, setViewMode] = useState<ViewMode>(() => persistedNewsSession.viewMode);
  const [readerUrl, setReaderUrl] = useState<string>(() => persistedNewsSession.readerUrl);
  const [readerTitle, setReaderTitle] = useState<string>(() => persistedNewsSession.readerTitle);
  const [systemDark, setSystemDark] = useState<boolean>(() =>
    typeof window !== "undefined" && window.matchMedia
      ? window.matchMedia("(prefers-color-scheme: dark)").matches
      : false
  );

  useEffect(() => {
    return subscribeSystemTheme((prefersDark) => setSystemDark(prefersDark));
  }, []);

  const themeMode = normalizeThemeMode(settings?.themeMode);
  const isAppDark = resolveTheme(themeMode, systemDark) === "dark";
  const newsDarkWeb = settings?.newsDarkWeb ?? true;

  // Keep embedded news WebView synchronized whenever app theme mode or system theme changes
  useEffect(() => {
    void api.newsBrowserEvalAction("sync_config").catch(() => {});
  }, [isAppDark, themeMode, newsDarkWeb]);

  const handleToggleDarkWeb = async () => {
    try {
      const saved = await api.patchSettings({ newsDarkWeb: !newsDarkWeb });
      onSettingsChanged(saved);
    } catch (e) {
      showToast({
        kind: "error",
        title: "切换网页深色失败",
        message: String(e),
      });
    }
  };

  const [feeds, setFeeds] = useState<Partial<Record<NewsSourceId, NewsFeedSnapshot>>>(
    () => persistedNewsSession.feeds
  );
  const [loadingMap, setLoadingMap] = useState<Partial<Record<NewsSourceId, boolean>>>({});
  const [errorMap, setErrorMap] = useState<Partial<Record<NewsSourceId, string | null>>>({});
  const [searchQuery, setSearchQuery] = useState("");

  const [status, setStatus] = useState<NewsBrowserStatus | null>(null);
  const [toast, setToast] = useState<MetaActionToast | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  // When restoring an open article/web view after returning from another tab, verify the backend
  // child WebView is still alive before calling `newsBrowserSync(true)` so we never defeat the
  // 2-minute idle/in-game auto-release limit.
  const [restoreVerified, setRestoreVerified] = useState<boolean>(
    () => persistedNewsSession.viewMode === "list"
  );

  // Keep module-level session synced so tab switching preserves reading state
  useEffect(() => {
    persistedNewsSession.source = source;
    persistedNewsSession.viewMode = viewMode;
    persistedNewsSession.readerUrl = readerUrl;
    persistedNewsSession.readerTitle = readerTitle;
  }, [source, viewMode, readerUrl, readerTitle]);

  useEffect(() => {
    persistedNewsSession.feeds = feeds;
  }, [feeds]);

  // Hide child WebView ONLY when NewsBrowser actually unmounts (leaving the News tab)
  useEffect(() => {
    return () => {
      api.newsBrowserSync(false, 0, 0, 0, 0, null).catch(() => {});
    };
  }, []);

  const currentTabMeta = useMemo(
    () => SOURCE_TABS.find((t) => t.id === source) ?? SOURCE_TABS[0],
    [source]
  );

  const currentFeed = feeds[source] ?? null;
  const isLoading = Boolean(loadingMap[source]);
  const currentError = errorMap[source] ?? null;
  const showWebView = viewMode === "article" || viewMode === "web";

  const showToast = useCallback((t: MetaActionToast) => {
    setToast(t);
    if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setToast(null), 3200);
  }, []);

  const loadFeed = useCallback(async (targetSource: NewsSourceId, forceRefresh = false) => {
    setLoadingMap((prev) => ({ ...prev, [targetSource]: true }));
    setErrorMap((prev) => ({ ...prev, [targetSource]: null }));
    try {
      const snap = await api.getNewsFeed(targetSource, forceRefresh);
      setFeeds((prev) => ({ ...prev, [targetSource]: snap }));
    } catch (e) {
      setErrorMap((prev) => ({ ...prev, [targetSource]: String(e) }));
    } finally {
      setLoadingMap((prev) => ({ ...prev, [targetSource]: false }));
    }
  }, []);

  // Lazily load each source when selected if missing or expired (> 15 min TTL);
  // stop auto-retrying after an error so offline/failing sources never spin in a loop.
  useEffect(() => {
    const existing = feeds[source];
    const nowSec = Math.floor(Date.now() / 1000);
    const isExpired =
      Boolean(existing) &&
      (!existing?.updatedAt || nowSec - existing.updatedAt >= 15 * 60);
    if ((!existing || isExpired) && !loadingMap[source] && !errorMap[source]) {
      void loadFeed(source, isExpired);
    }
  }, [source, feeds, loadingMap, errorMap, loadFeed]);

  // Listen to backend news feed & status updates, and verify restored reader session
  useEffect(() => {
    let cancelled = false;
    api
      .newsBrowserStatus()
      .then((st) => {
        if (cancelled) return;
        setStatus(st);
        if (persistedNewsSession.viewMode !== "list" && !st.active) {
          // WebView was auto-released (e.g. > 2 min idle/in-game) while away -> return to list
          resetPersistedNewsReader();
          setViewMode("list");
          setReaderUrl("");
          setReaderTitle("");
        } else if (st.active && st.currentUrl) {
          setReaderUrl(st.currentUrl);
          if (st.pageTitle) setReaderTitle(st.pageTitle);
        }
        setRestoreVerified(true);
      })
      .catch(() => {
        if (!cancelled) setRestoreVerified(true);
      });

    const unlisteners = [
      events.onNewsFeedUpdated((snap) => {
        const src = snap.source as NewsSourceId;
        if (src === "blizzard" || src === "iyingdi" || src === "dashen") {
          setFeeds((prev) => ({ ...prev, [src]: snap }));
          setLoadingMap((prev) => ({ ...prev, [src]: false }));
          setErrorMap((prev) => ({ ...prev, [src]: null }));
        }
      }),
      events.onNewsStatusUpdated((st) => {
        setStatus(st);
        if (!st.active) {
          resetPersistedNewsReader();
          setViewMode("list");
          setReaderUrl("");
          setReaderTitle("");
        } else {
          // Record live navigation in session for tab-switch restore without re-triggering syncWebView
          if (st.currentUrl) persistedNewsSession.readerUrl = st.currentUrl;
          if (st.pageTitle) persistedNewsSession.readerTitle = st.pageTitle;
        }
      }),
    ];

    return () => {
      cancelled = true;
      unlisteners.forEach((p) => p.then((fn) => fn()).catch(() => {}));
      if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    };
  }, []);

  // Pending explicit navigation URL; consumed once when opening/switching articles so
  // subsequent window resizes only sync bounds & visibility without jumping back to an older URL.
  const pendingNavUrlRef = useRef<string | null>(null);

  // Sync embedded child WebView position & visibility (separate from navigation)
  const syncWebView = useCallback(async () => {
    if (!restoreVerified) return;
    if (!showWebView) {
      await api.newsBrowserSync(false, 0, 0, 0, 0, null).catch(() => {});
      return;
    }
    const el = webHostRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.width < 20 || rect.height < 20) return;
    const navUrl = pendingNavUrlRef.current;
    pendingNavUrlRef.current = null;
    try {
      const st = await api.newsBrowserSync(
        true,
        Math.round(rect.left),
        Math.round(rect.top),
        Math.round(rect.width),
        Math.round(rect.height),
        navUrl
      );
      setStatus(st);
    } catch (e) {
      showToast({
        kind: "error",
        title: "内置阅读器加载失败",
        message: String(e),
      });
    }
  }, [restoreVerified, showWebView, showToast]);

  useEffect(() => {
    const rafId = window.requestAnimationFrame(() => {
      void syncWebView();
    });

    const el = webHostRef.current;
    let ro: ResizeObserver | null = null;
    if (el) {
      ro = new ResizeObserver(() => {
        void syncWebView();
      });
      ro.observe(el);
    }

    const onWinResize = () => {
      void syncWebView();
    };
    window.addEventListener("resize", onWinResize);

    return () => {
      window.cancelAnimationFrame(rafId);
      ro?.disconnect();
      window.removeEventListener("resize", onWinResize);
    };
  }, [syncWebView]);

  // Re-sync bounds whenever toast banner changes height while WebView is shown
  useEffect(() => {
    if (!showWebView) return;
    const id = window.requestAnimationFrame(() => {
      void syncWebView();
    });
    return () => window.cancelAnimationFrame(id);
  }, [showWebView, toast, syncWebView]);

  const handleSelectSource = (next: NewsSourceId) => {
    setSource(next);
    setSearchQuery("");
    if (viewMode === "web") {
      const nextMeta = SOURCE_TABS.find((t) => t.id === next) ?? SOURCE_TABS[0];
      pendingNavUrlRef.current = nextMeta.url;
      setReaderUrl(nextMeta.url);
      setReaderTitle(nextMeta.label);
      void api.newsBrowserNavigate(nextMeta.url).catch(() => {});
    } else if (viewMode === "article") {
      setViewMode("list");
    }
  };

  const handleOpenArticle = (item: NewsItem) => {
    setRestoreVerified(true);
    pendingNavUrlRef.current = item.url;
    setReaderUrl(item.url);
    setReaderTitle(item.title);
    setViewMode("article");
  };

  const handleOpenRawWeb = () => {
    setRestoreVerified(true);
    pendingNavUrlRef.current = currentTabMeta.url;
    setReaderUrl(currentTabMeta.url);
    setReaderTitle(currentTabMeta.label);
    setViewMode("web");
  };

  const handleBackToList = () => {
    setViewMode("list");
  };

  const handleReleaseMemory = async () => {
    try {
      const st = await api.newsBrowserDestroy();
      setStatus(st);
      if (showWebView) {
        setViewMode("list");
      }
      showToast({
        kind: "copy",
        title: "已释放阅读器内存",
        message: "内置资讯子 WebView 已销毁，下次打开文章时按需重建",
      });
    } catch (e) {
      showToast({
        kind: "error",
        title: "释放失败",
        message: String(e),
      });
    }
  };

  const filteredItems = useMemo(() => {
    const items = currentFeed?.items ?? [];
    const q = searchQuery.trim().toLowerCase();
    if (!q) return items;
    return items.filter((it) => {
      return (
        it.title.toLowerCase().includes(q) ||
        it.summary.toLowerCase().includes(q) ||
        (it.author || "").toLowerCase().includes(q) ||
        it.tags.some((tag) => tag.toLowerCase().includes(q))
      );
    });
  }, [currentFeed, searchQuery]);

  return (
    <div className="flex h-full min-h-0 flex-col bg-[var(--bg)]">
      {/* Top Header Bar */}
      <div className="shrink-0 border-b border-[var(--border)] bg-[var(--bg-elevated)]/85 backdrop-blur-md px-5 py-3 space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2.5">
          {/* Source Sub-tabs */}
          <div className="flex items-center gap-1.5">
            {showWebView && (
              <button
                type="button"
                onClick={handleBackToList}
                className="apple-btn-secondary mr-1 inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-semibold"
              >
                <ArrowLeft className="h-3.5 w-3.5" />
                返回列表
              </button>
            )}
            <div className="inline-flex items-center rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-1">
              {SOURCE_TABS.map((tab) => {
                const active = source === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    onClick={() => handleSelectSource(tab.id)}
                    className={`rounded-lg px-3 py-1.5 text-xs font-medium transition-all ${
                      active
                        ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-sm ring-1 ring-[var(--border-strong)] font-semibold"
                        : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    {tab.label}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Right Controls */}
          <div className="flex flex-wrap items-center gap-2">
            {!showWebView ? (
              <>
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[var(--text-tertiary)]" />
                  <input
                    type="text"
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    placeholder="搜索资讯标题或内容..."
                    className="apple-input w-48 rounded-xl py-1.5 pl-8 pr-7 text-xs"
                  />
                  {searchQuery && (
                    <button
                      type="button"
                      onClick={() => setSearchQuery("")}
                      className="absolute right-2 top-1/2 -translate-y-1/2 text-[var(--text-tertiary)] hover:text-[var(--text-primary)]"
                    >
                      <X className="h-3 w-3" />
                    </button>
                  )}
                </div>

                <button
                  type="button"
                  disabled={isLoading}
                  onClick={() => void loadFeed(source, true)}
                  className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                  title="强制拉取最新列表（忽略 15 分钟缓存）"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${isLoading ? "animate-spin" : ""}`} />
                  刷新
                </button>

                <button
                  type="button"
                  onClick={handleOpenRawWeb}
                  className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium"
                  title={`在内置浏览器中打开${currentTabMeta.label}原网页`}
                >
                  <Globe className="h-3.5 w-3.5" />
                  原网页
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  onClick={() => void api.newsBrowserEvalAction("back")}
                  className="apple-btn-secondary rounded-xl p-1.5 text-xs"
                  title="页面后退"
                >
                  <ArrowLeft className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => void api.newsBrowserEvalAction("reload")}
                  className="apple-btn-secondary rounded-xl p-1.5 text-xs"
                  title="刷新当前页面"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => void api.newsBrowserOpenExternal(status?.currentUrl || readerUrl)}
                  className="apple-btn-secondary inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium"
                  title="在系统默认浏览器中打开当前页"
                >
                  <ExternalLink className="h-3.5 w-3.5" />
                  外开
                </button>
              </>
            )}

            {isAppDark && (
              <button
                type="button"
                onClick={() => void handleToggleDarkWeb()}
                className={`inline-flex items-center gap-1.5 rounded-xl border px-2.5 py-1.5 text-xs font-medium transition ${
                  newsDarkWeb
                    ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
                    : "apple-btn-secondary"
                }`}
                title="深色模式下自动将国服官网、旅法师营地、网易大神网页转为深色阅读样式（图片保持原色）"
              >
                <Moon className="h-3.5 w-3.5" />
                {newsDarkWeb ? "网页深色" : "原版浅色"}
              </button>
            )}

            {status?.active && (
              <button
                type="button"
                onClick={handleReleaseMemory}
                className="apple-btn-secondary inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium text-amber-600 dark:text-amber-300"
                title="立即销毁内置资讯子 WebView 以释放渲染进程内存（离开页面或对局中 2 分钟也会自动释放）"
              >
                <Power className="h-3.5 w-3.5" />
                释放内存
              </button>
            )}
          </div>
        </div>

        {/* Sub-info strip */}
        {!showWebView ? (
          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--text-tertiary)]">
            <div className="flex items-center gap-2">
              <span className="font-medium text-[var(--text-secondary)]">
                {currentTabMeta.subtitle}
              </span>
              {currentFeed && (
                <>
                  <span>·</span>
                  <span>共 {filteredItems.length} 条</span>
                  {currentFeed.updatedAt > 0 && (
                    <>
                      <span>·</span>
                      <span className="inline-flex items-center gap-1">
                        <Clock className="h-3 w-3" />
                        {formatUpdatedAt(currentFeed.updatedAt)}
                      </span>
                    </>
                  )}
                  {currentFeed.fetchMode && (
                    <span className="rounded-md bg-[var(--bg-subtle)] px-1.5 py-0.5 text-[10px]">
                      {fetchModeLabel(currentFeed.fetchMode)}
                    </span>
                  )}
                </>
              )}
            </div>
            <div>
              {status?.active
                ? "阅读器待命中（离开页面或对局中 2 分钟后自动释放内存）"
                : "当前未启动资讯浏览器，0 额外渲染进程占用"}
            </div>
          </div>
        ) : (
          <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--text-secondary)]">
            <div className="flex min-w-0 items-center gap-1.5">
              <BookOpen className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
              <span className="truncate font-medium text-[var(--text-primary)]">
                {status?.pageTitle || readerTitle || currentTabMeta.label}
              </span>
            </div>
            <span className="shrink-0 text-[10px] text-[var(--text-tertiary)]">
              站内链接页内打开 · 外链系统浏览器打开
            </span>
          </div>
        )}

        {/* Toast Banner */}
        {toast && (
          <div
            className={`flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs ${
              toast.kind === "error"
                ? "border-rose-500/35 bg-rose-500/10 text-rose-700 dark:text-rose-200"
                : "border-emerald-500/35 bg-emerald-500/10 text-emerald-700 dark:text-emerald-200"
            }`}
          >
            <div className="flex items-center gap-2 min-w-0">
              {toast.kind === "error" ? (
                <AlertCircle className="h-4 w-4 shrink-0" />
              ) : (
                <CheckCircle2 className="h-4 w-4 shrink-0" />
              )}
              <span className="font-semibold shrink-0">{toast.title}</span>
              <span className="truncate opacity-85">{toast.message}</span>
            </div>
            <button type="button" onClick={() => setToast(null)} className="opacity-70 hover:opacity-100">
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}
      </div>

      {/* Main Content Area */}
      {showWebView ? (
        <div
          ref={webHostRef}
          className="relative flex-1 min-h-0 bg-[var(--bg-subtle)] flex items-center justify-center"
        >
          <div className="flex flex-col items-center gap-2 text-xs text-[var(--text-tertiary)]">
            <RefreshCw className="h-5 w-5 animate-spin opacity-60" />
            <span>正在加载阅读器页面…</span>
          </div>
        </div>
      ) : (
        <div className="flex-1 min-h-0 overflow-y-auto p-5">
          {currentError && filteredItems.length === 0 ? (
            <div className="mx-auto max-w-lg rounded-2xl border border-amber-500/30 bg-amber-500/8 p-6 text-center space-y-3">
              <AlertCircle className="mx-auto h-7 w-7 text-amber-500" />
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                暂时未能解析到{currentTabMeta.label}列表
              </div>
              <div className="text-xs text-[var(--text-secondary)] break-words">
                {currentError}
              </div>
              <div className="flex items-center justify-center gap-2 pt-1">
                <button
                  type="button"
                  onClick={() => void loadFeed(source, true)}
                  className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  重试拉取
                </button>
                <button
                  type="button"
                  onClick={handleOpenRawWeb}
                  className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold"
                >
                  <Globe className="h-3.5 w-3.5" />
                  切到原网页浏览
                </button>
              </div>
            </div>
          ) : isLoading && filteredItems.length === 0 ? (
            <div className="mx-auto max-w-4xl space-y-3">
              {Array.from({ length: 5 }).map((_, i) => (
                <div
                  key={i}
                  className="apple-card flex gap-4 p-4 animate-pulse"
                >
                  <div className="h-24 w-40 shrink-0 rounded-xl bg-[var(--bg-subtle)]" />
                  <div className="flex-1 space-y-2.5 py-1">
                    <div className="h-4 w-3/4 rounded bg-[var(--bg-subtle)]" />
                    <div className="h-3 w-full rounded bg-[var(--bg-subtle)]" />
                    <div className="h-3 w-1/2 rounded bg-[var(--bg-subtle)]" />
                  </div>
                </div>
              ))}
            </div>
          ) : filteredItems.length === 0 ? (
            <div className="mx-auto max-w-md py-16 text-center space-y-2">
              <Newspaper className="mx-auto h-8 w-8 text-[var(--text-tertiary)] opacity-60" />
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                {searchQuery ? "没有匹配的资讯条目" : "暂无资讯内容"}
              </div>
              <div className="text-xs text-[var(--text-tertiary)]">
                {searchQuery
                  ? "试试更换其他关键词或清空搜索框"
                  : "点击右上角「刷新」或「原网页」查看最新内容"}
              </div>
            </div>
          ) : (
            <div className="mx-auto max-w-4xl space-y-3">
              {currentError && (
                <div className="flex items-center justify-between gap-2 rounded-xl border border-amber-500/30 bg-amber-500/10 px-3.5 py-2 text-xs text-amber-700 dark:text-amber-300">
                  <span>最新刷新失败（当前展示本地缓存）：{currentError}</span>
                  <button
                    type="button"
                    onClick={handleOpenRawWeb}
                    className="shrink-0 font-semibold underline"
                  >
                    打开原网页
                  </button>
                </div>
              )}

              {filteredItems.map((item) => (
                <div
                  key={item.id}
                  role="button"
                  tabIndex={0}
                  onClick={() => handleOpenArticle(item)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      handleOpenArticle(item);
                    }
                  }}
                  className="apple-card group flex flex-col sm:flex-row gap-4 p-4 cursor-pointer transition-all hover:border-[var(--accent-border)] hover:shadow-md focus:outline-none focus:ring-2 focus:ring-[var(--accent)]"
                >
                  {item.coverImage && (
                    <div className="relative h-36 sm:h-28 sm:w-48 shrink-0 overflow-hidden rounded-xl bg-[var(--bg-subtle)] border border-[var(--border)]">
                      <img
                        src={item.coverImage}
                        alt={item.title}
                        loading="lazy"
                        referrerPolicy="no-referrer"
                        className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
                        onError={(e) => {
                          (e.currentTarget.parentElement as HTMLElement | null)?.classList.add(
                            "hidden"
                          );
                        }}
                      />
                    </div>
                  )}

                  <div className="flex min-w-0 flex-1 flex-col justify-between gap-2">
                    <div className="space-y-1.5">
                      <div className="flex items-start justify-between gap-2">
                        <h3 className="text-sm font-semibold leading-snug text-[var(--text-primary)] group-hover:text-[var(--accent-text)] transition-colors line-clamp-2">
                          {item.title}
                        </h3>
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            void api.newsBrowserOpenExternal(item.url);
                          }}
                          title="在系统浏览器中打开"
                          className="shrink-0 rounded-lg p-1 text-[var(--text-tertiary)] opacity-0 group-hover:opacity-100 hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] transition"
                        >
                          <ExternalLink className="h-3.5 w-3.5" />
                        </button>
                      </div>

                      {item.summary && (
                        <p className="text-xs leading-relaxed text-[var(--text-secondary)] line-clamp-2">
                          {item.summary}
                        </p>
                      )}
                    </div>

                    <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5 text-[11px] text-[var(--text-tertiary)]">
                      <div className="flex flex-wrap items-center gap-1.5">
                        {item.tags.slice(0, 3).map((tag) => (
                          <span
                            key={tag}
                            className={`rounded-md border px-1.5 py-0.5 text-[10px] font-medium ${currentTabMeta.badgeColor}`}
                          >
                            {tag}
                          </span>
                        ))}
                        {item.author && (
                          <span className="truncate max-w-[140px]">{item.author}</span>
                        )}
                      </div>

                      <div className="flex items-center gap-2 shrink-0">
                        {item.metrics && <span>{item.metrics}</span>}
                        {item.publishedText && (
                          <span className="inline-flex items-center gap-1">
                            <Clock className="h-3 w-3" />
                            {item.publishedText}
                          </span>
                        )}
                      </div>
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
