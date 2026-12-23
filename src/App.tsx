import React, { useCallback, useEffect, useRef, useState } from "react";
import { subscribeGame } from "./lib/gameSubscription";
import {
  AlertTriangle,
  ArrowRight,
  BarChart3,
  BookOpen,
  CheckCircle2,
  Database,
  Download,
  Film,
  Globe,
  Layers,
  Lock,
  Monitor,
  Moon,
  Newspaper,
  Plug,
  RefreshCw,
  Settings,
  Sparkles,
  Sun,
  Unlock,
  Users,
} from "lucide-react";
import { api, events } from "./lib/tauri";
import {
  applyMainTheme,
  normalizeThemeMode,
  readCachedThemeMode,
  subscribeSystemTheme,
} from "./lib/theme";
import type {
  AppSettings,
  CardDbStatus,
  Deck,
  DecodedDeckPreview,
  GameSummary,
  LogConfigStatus,
  MatchRecord,
  MatchStatsOverview,
  RecorderStatus,
  RecordingStorageSummary,
  ThemeMode,
} from "./types/tracker";
import { BrandLogo } from "./components/BrandLogo";
import { BnetAccountManager } from "./components/BnetAccountManager";
import { CardBrowser } from "./components/CardBrowser";
import { DeckLibrary } from "./components/DeckLibrary";
import { MatchStats } from "./components/MatchStats";
import { MetaBrowser } from "./components/MetaBrowser";
import { NewsBrowser, resetPersistedNewsReader } from "./components/NewsBrowser";
import { PluginsPage } from "./components/PluginsPage";
import { SettingsPage } from "./components/SettingsPage";
import { formatTime } from "./components/ReplayVideoModal";

type TabId = "decks" | "cards" | "meta" | "news" | "stats" | "accounts" | "plugins" | "settings";

class TabErrorBoundary extends React.Component<
  { children: React.ReactNode; resetKey: string },
  { error: string | null }
> {
  constructor(props: { children: React.ReactNode; resetKey: string }) {
    super(props);
    this.state = { error: null };
  }
  static getDerivedStateFromError(err: Error) {
    return { error: err?.message || String(err) };
  }
  componentDidCatch(_err: Error, info: React.ErrorInfo) {
    const stack = info?.componentStack ? ` | ${info.componentStack.slice(0, 600)}` : "";
    void api.writeFrontendLog(
      "ERROR",
      `react-boundary:${this.props.resetKey}`,
      `React render failed${stack}`
    );
  }
  componentDidUpdate(prevProps: { resetKey: string }) {
    if (prevProps.resetKey !== this.props.resetKey && this.state.error) {
      this.setState({ error: null });
    }
  }
  render() {
    if (this.state.error) {
      return (
        <div className="mx-auto max-w-xl rounded-2xl border border-rose-500/30 bg-rose-500/10 p-6 text-xs text-rose-700 dark:text-rose-200 space-y-2">
          <div className="text-sm font-semibold">页面渲染出现异常</div>
          <div className="font-mono break-all opacity-90">{this.props.resetKey === "accounts" ? "请刷新账号页面后重试" : this.state.error}</div>
          <button
            type="button"
            onClick={() => this.setState({ error: null })}
            className="apple-btn-primary rounded-lg px-3 py-1.5 font-semibold"
          >
            重试渲染
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

const THEME_OPTIONS: { id: ThemeMode; label: string; icon: React.ReactNode }[] = [
  { id: "light", label: "浅色", icon: <Sun className="h-3.5 w-3.5" /> },
  { id: "system", label: "随系统", icon: <Monitor className="h-3.5 w-3.5" /> },
  { id: "dark", label: "深色", icon: <Moon className="h-3.5 w-3.5" /> },
];

export const App: React.FC = () => {
  const [tab, setTab] = useState<TabId>("decks");
  const [statsDeck, setStatsDeck] = useState<Pick<Deck, "id" | "name"> | null>(null);
  const [focusDeckId, setFocusDeckId] = useState<string | null>(null);
  const [decks, setDecks] = useState<Deck[]>([]);
  const [gameState, setGameState] = useState<GameSummary | null>(null);
  const gameSubscription = useRef<ReturnType<typeof subscribeGame<GameSummary>> | null>(null);
  const [stats, setStats] = useState<MatchStatsOverview | null>(null);
  const [matches, setMatches] = useState<MatchRecord[]>([]);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const settingsSubscription = useRef<ReturnType<typeof subscribeGame<AppSettings>> | null>(null);
  const [storageWarning, setStorageWarning] = useState<string | null>(null);
  const [saveError, setSaveError] = useState(false);
  const [themeMode, setThemeMode] = useState<ThemeMode>(() => readCachedThemeMode());
  const [logConfig, setLogConfig] = useState<LogConfigStatus | null>(null);
  const [cardDb, setCardDb] = useState<CardDbStatus | null>(null);
  const [hearthstoneRunning, setHearthstoneRunning] = useState(false);
  const [onboardingStep, setOnboardingStep] = useState<1 | 2>(1);
  const [syncingOnboardingDb, setSyncingOnboardingDb] = useState(false);
  const [onboardingDbError, setOnboardingDbError] = useState<string | null>(null);
  const [savingRecordingChoice, setSavingRecordingChoice] = useState(false);
  const [clipboardPreview, setClipboardPreview] = useState<DecodedDeckPreview | null>(null);
  const [recorderStatus, setRecorderStatus] = useState<RecorderStatus | null>(null);
  const [recordingSummary, setRecordingSummary] = useState<RecordingStorageSummary | null>(null);
  const [initErrors, setInitErrors] = useState<string[]>([]);

  // Sync resolved theme to DOM whenever mode or OS preference changes
  useEffect(() => {
    applyMainTheme(themeMode);
    if (themeMode !== "system") return;
    return subscribeSystemTheme(() => {
      applyMainTheme("system");
    });
  }, [themeMode]);

  // Keep local themeMode in sync with persisted backend settings
  useEffect(() => {
    if (settings?.themeMode) {
      setThemeMode(normalizeThemeMode(settings.themeMode));
    }
  }, [settings?.themeMode]);

  const handleThemeModeChange = useCallback(
    async (nextMode: ThemeMode) => {
      if (settings) {
        try {
          const saved = await api.patchSettings({ themeMode: nextMode });
          setSettings(saved);
        } catch (err) {
          console.error("Failed to persist themeMode:", err);
        }
      }
    },
    [settings]
  );

  const refreshDecks = useCallback(async () => {
    setDecks(await api.listDecks());
  }, []);

  const refreshRecordingSummary = useCallback(async () => {
    setRecordingSummary(await api.getRecordingStorageSummary());
  }, []);

  const refreshMatches = useCallback(async () => {
    const [s, m, recSum] = await Promise.all([
      api.getMatchStats(),
      api.listMatches(100),
      api.getRecordingStorageSummary(),
    ]);
    setStats(s);
    setMatches(m);
    setRecordingSummary(recSum);
  }, []);

  const loadInitialData = useCallback(async () => {
    gameSubscription.current?.close();
    const game = subscribeGame(events.onGameSummary, api.getGameSummary, setGameState);
    gameSubscription.current = game;
    settingsSubscription.current?.close();
    const prefs = subscribeGame(events.onSettingsUpdated, api.getSettings, setSettings);
    settingsSubscription.current = prefs;
    const tasks: Array<{ label: string; run: () => Promise<void> }> = [
      { label: "卡组库", run: () => api.listDecks().then(setDecks) },
      { label: "对局状态", run: game.refresh },
      { label: "战绩总览", run: () => api.getMatchStats().then(setStats) },
      { label: "近期战绩", run: () => api.listMatches(100).then(setMatches) },
      { label: "应用设置", run: prefs.refresh },
      {
        label: "炉石进程检测",
        run: () => api.isHearthstoneRunning().then(setHearthstoneRunning),
      },
      { label: "日志配置状态", run: () => api.getLogConfigStatus().then(setLogConfig) },
      { label: "卡牌数据库状态", run: () => api.getCardDbStatus().then(setCardDb) },
      { label: "录屏状态", run: () => api.getRecorderStatus().then(setRecorderStatus) },
      {
        label: "录像空间统计",
        run: () => api.getRecordingStorageSummary().then(setRecordingSummary),
      },
    ];
    const results = await Promise.allSettled(tasks.map((t) => t.run()));
    const failed: string[] = [];
    results.forEach((res, idx) => {
      if (res.status === "rejected") {
        const label = tasks[idx].label;
        console.error(`[HearthLens] Init failed (${label}):`, res.reason);
        void api.writeFrontendLog("ERROR", "main-init", `${label}加载失败`);
        failed.push(`${label}：${String(res.reason)}`);
      }
    });
    setInitErrors(failed);
  }, []);

  useEffect(() => {
    void loadInitialData();
    const warnings = subscribeGame(events.onPendingWarning, api.getPendingWarning, setStorageWarning);
    void warnings.refresh().catch(console.error);
    const onSaveError = () => setSaveError(true);
    window.addEventListener("hearthlens-settings-error", onSaveError);

    const unlisteners: Array<Promise<() => void>> = [
      events.onDecksUpdated(refreshDecks),
      events.onMatchesUpdated(refreshMatches),
      events.onClipboardDeck((preview) => {
        setClipboardPreview(preview);
      }),
      events.onCardDbUpdated(setCardDb),
      events.onHearthstoneRunningChanged(setHearthstoneRunning),
      events.onRecorderStatus(setRecorderStatus),
      events.onNewsStatusUpdated((st) => {
        if (!st.active) {
          resetPersistedNewsReader();
        }
      }),
      events.onNavigateMainTab((nextTab) => {
        if (
          nextTab === "decks" ||
          nextTab === "cards" ||
          nextTab === "meta" ||
          nextTab === "news" ||
          nextTab === "stats" ||
          nextTab === "accounts" ||
          nextTab === "plugins" ||
          nextTab === "settings"
        ) {
          setStatsDeck(null);
          setFocusDeckId(null);
          setTab(nextTab);
        }
      }),
    ];

    return () => {
      gameSubscription.current?.close();
      settingsSubscription.current?.close();
      warnings.close();
      window.removeEventListener("hearthlens-settings-error", onSaveError);
      unlisteners.forEach((p) => p.then((fn) => fn()));
    };
  }, [loadInitialData, refreshDecks, refreshMatches]);

  const isOverlayLocked = settings?.overlayLocked ?? true;
  const canToggleOverlayLock = !isOverlayLocked || hearthstoneRunning;

  const toggleOverlayLock = async () => {
    if (!canToggleOverlayLock) return;
    try {
      const next = await api.setOverlayLocked(!isOverlayLocked);
      setSettings(next);
    } catch (err) {
      console.error("Failed to toggle overlay lock:", err);
    }
  };

  const handleOnboardingSyncCardDb = async () => {
    if (syncingOnboardingDb) return;
    setSyncingOnboardingDb(true);
    setOnboardingDbError(null);
    try {
      const targetLocale = settings?.locale ?? "zhCN";
      const status = await api.syncCardDb(targetLocale);
      setCardDb(status);
    } catch (err) {
      setOnboardingDbError(String(err));
    } finally {
      setSyncingOnboardingDb(false);
    }
  };

  const handleRecordingOnboardingChoice = async (enable: boolean) => {
    if (!settings || savingRecordingChoice) return;
    setSavingRecordingChoice(true);
    try {
      const saved = await api.patchSettings({
        recordingEnabled: enable,
        recordingPrompted: true,
      });
      setSettings(saved);
    } catch (err) {
      console.error("Failed to save recording onboarding choice:", err);
    } finally {
      setSavingRecordingChoice(false);
    }
  };

  const isCardDbReady = Boolean(
    cardDb && (cardDb.source === "hearthstonejson" || cardDb.source === "local-cache")
  );
  const showFirstLaunchWizard = Boolean(settings && !settings.recordingPrompted);

  const navItems: { id: TabId; label: string; icon: React.ReactNode }[] = [
    { id: "decks", label: "卡组库", icon: <Layers className="h-4 w-4" /> },
    { id: "cards", label: "卡牌图鉴", icon: <BookOpen className="h-4 w-4" /> },
    { id: "meta", label: "环境卡组", icon: <Globe className="h-4 w-4" /> },
    { id: "news", label: "最新资讯", icon: <Newspaper className="h-4 w-4" /> },
    { id: "stats", label: "战绩统计", icon: <BarChart3 className="h-4 w-4" /> },
    { id: "accounts", label: "战网账号", icon: <Users className="h-4 w-4" /> },
    { id: "plugins", label: "扩展插件", icon: <Plug className="h-4 w-4" /> },
    { id: "settings", label: "系统设置", icon: <Settings className="h-4 w-4" /> },
  ];

  // Ensure the native child WebViews are strictly hidden whenever not on their respective tabs
  useEffect(() => {
    if (tab !== "meta") {
      api.metaBrowserSync(false, 0, 0, 0, 0).catch(() => {});
    }
    if (tab !== "news") {
      api.newsBrowserSync(false, 0, 0, 0, 0, null).catch(() => {});
    }
  }, [tab]);

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[var(--bg)] text-[var(--text-primary)] transition-colors duration-200">
      {/* Sidebar */}
      <aside className="apple-sidebar flex w-60 shrink-0 flex-col justify-between p-4">
        <div className="space-y-6">
          {/* Brand */}
          <div className="flex items-center gap-3 px-1.5 pt-0.5">
            <BrandLogo />
            <div className="min-w-0">
              <div className="text-sm font-bold tracking-tight text-[var(--text-primary)]">
                HearthLens
              </div>
              <div className="text-[11px] text-[var(--text-secondary)]">炉石传说记牌器</div>
            </div>
          </div>

          {/* Nav */}
          <nav className="space-y-1">
            {navItems.map((item) => {
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  onClick={() => { setStatsDeck(null); setFocusDeckId(null); setTab(item.id); }}
                  className={`flex w-full items-center gap-2.5 rounded-xl px-3 py-2.5 text-xs font-medium transition-all ${
                    active
                      ? "bg-[var(--accent-soft)] text-[var(--accent-text)] border border-[var(--accent-border)] font-semibold"
                      : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] border border-transparent"
                  }`}
                >
                  {item.icon}
                  {item.label}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Bottom Controls */}
        <div className="space-y-2.5 border-t border-[var(--border)] pt-3.5">
          {/* Overlay Unlock Drag Control */}
          <button
            onClick={toggleOverlayLock}
            disabled={!canToggleOverlayLock}
            title={
              !canToggleOverlayLock
                ? "请先启动《炉石传说》后再解锁浮窗拖拽"
                : isOverlayLocked
                  ? "解锁并立即切至炉石游戏画面调整浮窗位置"
                  : "锁定浮窗恢复鼠标穿透"
            }
            className={`flex w-full items-center justify-center gap-2 rounded-xl border px-3 py-2 text-xs font-semibold transition ${
              !canToggleOverlayLock
                ? "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-tertiary)] opacity-60 cursor-not-allowed font-medium"
                : isOverlayLocked
                  ? "apple-btn-primary border-transparent shadow-sm"
                  : "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
            }`}
          >
            {isOverlayLocked ? (
              <>
                <Lock className="h-3.5 w-3.5" />
                {hearthstoneRunning ? "解锁浮窗拖拽" : "解锁拖拽（需先开游戏）"}
              </>
            ) : (
              <>
                <Unlock className="h-3.5 w-3.5" /> 锁定浮窗穿透
              </>
            )}
          </button>

          {/* Compact 3-way Theme Segmented Switcher */}
          <div
            className="grid grid-cols-3 gap-0.5 rounded-xl bg-[var(--bg-subtle)] p-1 border border-[var(--border)]"
            role="radiogroup"
            aria-label="外观主题"
          >
            {THEME_OPTIONS.map((opt) => {
              const active = themeMode === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  title={`切换为${opt.label}模式`}
                  onClick={() => handleThemeModeChange(opt.id)}
                  className={`flex items-center justify-center gap-1 rounded-lg py-1.5 text-[11px] font-medium transition-all ${
                    active
                      ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-sm ring-1 ring-[var(--border-strong)] font-semibold"
                      : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  {opt.icon}
                  <span>{opt.label}</span>
                </button>
              );
            })}
          </div>

          <div className="px-1 pt-0.5 text-[10px] text-[var(--text-tertiary)] flex items-center justify-between">
            <span>日志状态</span>
            <span
              className={
                logConfig?.configured
                  ? "font-medium text-emerald-600 dark:text-emerald-400"
                  : "font-medium text-amber-600 dark:text-amber-400"
              }
            >
              {logConfig?.configured ? "已就绪" : "待配置"}
            </span>
          </div>

          {recorderStatus?.recording && (
            <button
              onClick={() => { setStatsDeck(null); setTab("stats"); }}
              className="flex w-full items-center justify-between rounded-xl border border-rose-500/35 bg-rose-500/12 px-3 py-1.5 text-[11px] font-medium text-rose-700 dark:text-rose-200 hover:bg-rose-500/20 transition"
            >
              <span className="flex items-center gap-1.5">
                <span className="h-2 w-2 rounded-full bg-rose-500 animate-pulse" />
                REC 录屏中
              </span>
              <span className="font-mono">{formatTime(recorderStatus.elapsedSec)}</span>
            </button>
          )}
        </div>
      </aside>

      {/* Main Content */}
      <main
        className={`flex-1 ${
          tab === "meta" || tab === "news"
            ? "flex flex-col overflow-hidden"
            : "overflow-y-auto p-6"
        }`}
      >
        {storageWarning && (
          <div role="alert" className="mb-3 rounded-xl bg-amber-500/15 px-4 py-2 text-xs text-amber-700 dark:text-amber-300">
            {storageWarning}
          </div>
        )}
        {saveError && (
          <div role="alert" className="mb-3 flex justify-between rounded-xl bg-rose-500/15 px-4 py-2 text-xs">
            设置保存失败，请检查本地数据目录或稍后重试。
            <button type="button" onClick={() => setSaveError(false)}>关闭</button>
          </div>
        )}
        {/* Startup partial-failure feedback banner (C12) */}
        {tab !== "meta" && tab !== "news" && initErrors.length > 0 && (
          <div className="mb-4 flex items-center justify-between gap-3 rounded-2xl border border-amber-500/35 bg-amber-500/10 px-4 py-2.5 text-xs">
            <div className="min-w-0 text-amber-600 dark:text-amber-300">
              <span className="font-semibold">部分模块初始化失败：</span>
              <span className="break-all">{initErrors.join("；")}</span>
            </div>
            <div className="flex shrink-0 items-center gap-2">
              <button
                type="button"
                onClick={() => void loadInitialData()}
                className="apple-btn-secondary rounded-lg px-2.5 py-1 font-semibold"
              >
                重试
              </button>
              <button
                type="button"
                onClick={() => setInitErrors([])}
                className="text-[var(--text-tertiary)] hover:text-[var(--text-primary)] px-1"
              >
                忽略
              </button>
            </div>
          </div>
        )}

        {/* Auto-suggested deck banner (only offered outside active game so mid-game tracking never changes) */}
        {tab !== "meta" &&
          tab !== "news" &&
          !gameState?.inGame &&
          gameState?.suggestedDeckId &&
          gameState.suggestedDeckId !== gameState.activeDeckId && (
            <div className="mb-4 flex items-center justify-between rounded-2xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-4 py-2.5 text-xs">
              <div className="flex items-center gap-2 text-[var(--accent-text)] font-medium">
                <Sparkles className="h-4 w-4 text-[var(--accent)]" />
                检测到本局抽牌与已存卡组「{gameState.suggestedDeckName}」高度匹配
              </div>
              <button
                onClick={async () => {
                  await api.setActiveDeck(gameState.suggestedDeckId!);
                }}
                className="apple-btn-primary rounded-lg px-3 py-1 font-semibold"
              >
                一键切换追踪
              </button>
            </div>
          )}

        <TabErrorBoundary resetKey={tab}>
          {tab === "decks" && (
            <DeckLibrary
              decks={decks}
              initialDeckId={focusDeckId}
              onInitialDeckConsumed={() => setFocusDeckId(null)}
              activeDeckId={gameState?.activeDeckId}
              inGame={Boolean(gameState?.inGame)}
              clipboardPreview={clipboardPreview}
              onDismissClipboard={() => setClipboardPreview(null)}
              onDecksChanged={refreshDecks}
              settings={settings}
              onSettingsChanged={setSettings}
              deckStats={stats?.byDeck ?? []}
              onAnalyze={({ id, name }) => { setStatsDeck({ id, name }); setTab("stats"); }}
              onOpenMeta={() => { setStatsDeck(null); setFocusDeckId(null); setTab("meta"); }}
            />
          )}
          {tab === "cards" && (
            <CardBrowser
              cardDb={cardDb}
              decks={decks}
              settings={settings}
              onCardDbChanged={setCardDb}
              onOpenDeck={(deckId) => {
                setStatsDeck(null);
                setFocusDeckId(deckId);
                setTab("decks");
              }}
            />
          )}
          {tab === "meta" && (
            <MetaBrowser
              settings={settings}
              inGame={Boolean(gameState?.inGame)}
              onSettingsChanged={setSettings}
              onDecksChanged={refreshDecks}
            />
          )}
          {tab === "news" && (
            <NewsBrowser settings={settings} onSettingsChanged={setSettings} />
          )}
          {tab === "stats" && (
            <MatchStats
              initialDeck={statsDeck}
              stats={stats}
              matches={matches}
              recorderStatus={recorderStatus}
              storageSummary={recordingSummary}
              maxRecordingCount={settings?.recordingMaxCount ?? 10}
              onRefresh={refreshMatches}
            />
          )}
          {tab === "accounts" && (
            <BnetAccountManager
              settings={settings}
              hearthstoneRunning={hearthstoneRunning}
              inGame={Boolean(gameState?.inGame)}
              onSettingsChanged={setSettings}
            />
          )}
          {tab === "plugins" && (
            <PluginsPage
              settings={settings}
              hearthstoneRunning={hearthstoneRunning}
              onSettingsChanged={setSettings}
            />
          )}
          {tab === "settings" && (
            <SettingsPage
              settings={settings}
              logConfig={logConfig}
              cardDb={cardDb}
              storageSummary={recordingSummary}
              onSettingsChanged={setSettings}
              onLogConfigChanged={setLogConfig}
              onCardDbChanged={setCardDb}
              onStorageSummaryRefresh={refreshRecordingSummary}
            />
          )}
        </TabErrorBoundary>
      </main>

      {/* First-Launch 2-Step Setup Wizard (1. HearthstoneJSON Card DB -> 2. Auto Recording) */}
      {showFirstLaunchWizard && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm">
          <div className="apple-card w-full max-w-md rounded-2xl p-6 shadow-2xl space-y-4">
            {/* Step Progress Pill */}
            <div className="flex items-center justify-between text-[11px] text-[var(--text-tertiary)]">
              <span className="font-semibold text-[var(--text-secondary)]">首次启动引导</span>
              <div className="flex items-center gap-1.5">
                <span
                  className={`h-1.5 w-6 rounded-full transition-colors ${
                    onboardingStep === 1 ? "bg-[var(--accent)]" : "bg-emerald-500"
                  }`}
                />
                <span
                  className={`h-1.5 w-6 rounded-full transition-colors ${
                    onboardingStep === 2 ? "bg-[var(--accent)]" : "bg-[var(--border-strong)]"
                  }`}
                />
                <span className="ml-1 font-mono">{onboardingStep}/2</span>
              </div>
            </div>

            {onboardingStep === 1 ? (
              <>
                <div className="flex items-start gap-3">
                  <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)]">
                    <Database className="h-5 w-5" />
                  </div>
                  <div className="space-y-1">
                    <h2 className="text-base font-bold text-[var(--text-primary)]">
                      下载炉石全量卡牌数据
                    </h2>
                    <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                      首次使用建议从 <strong>HearthstoneJSON</strong> 同步最新全量卡牌库与中英对照字典，以正常解析所有标准/狂野卡组、发现池与环境卡组中文名。
                    </p>
                  </div>
                </div>

                {isCardDbReady ? (
                  <div className="flex items-start gap-2.5 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3.5 text-xs text-emerald-700 dark:text-emerald-200">
                    <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-500 mt-0.5" />
                    <div className="space-y-0.5">
                      <div className="font-semibold">全量卡牌数据已就绪</div>
                      <div className="text-[11px] opacity-90">
                        已本地缓存 {cardDb?.cardCount.toLocaleString()} 张卡牌数据（{cardDb?.locale}），后续启动将秒速从本地加载。
                      </div>
                    </div>
                  </div>
                ) : syncingOnboardingDb ? (
                  <div className="flex items-center gap-2.5 rounded-xl border border-[var(--accent-border)] bg-[var(--accent-soft)] p-3.5 text-xs text-[var(--accent-text)]">
                    <RefreshCw className="h-4 w-4 shrink-0 animate-spin text-[var(--accent)]" />
                    <div className="space-y-0.5">
                      <div className="font-semibold">正在下载 HearthstoneJSON 卡牌数据...</div>
                      <div className="text-[11px] opacity-85">
                        首次下载约需几秒至十余秒，完成后将自动缓存到本地。
                      </div>
                    </div>
                  </div>
                ) : onboardingDbError ? (
                  <div className="rounded-xl border border-rose-500/30 bg-rose-500/10 p-3.5 space-y-1 text-xs text-rose-700 dark:text-rose-200">
                    <div className="flex items-center gap-1.5 font-semibold">
                      <AlertTriangle className="h-4 w-4 shrink-0 text-rose-500" />
                      下载失败，请检查网络连接
                    </div>
                    <div className="text-[11px] opacity-90 break-all">{onboardingDbError}</div>
                    <div className="text-[11px] opacity-80">
                      你可以点击重试，或先跳过，稍后在「系统设置 → 卡牌数据库」中手动同步。
                    </div>
                  </div>
                ) : (
                  <div className="apple-subtle rounded-xl p-3.5 space-y-1.5 text-[11px] text-[var(--text-secondary)] leading-relaxed">
                    <div className="font-semibold text-[var(--text-primary)]">
                      当前状态：仅加载内置基础卡池（{cardDb?.cardCount ?? 0} 张）
                    </div>
                    <ul className="list-disc pl-4 space-y-0.5">
                      <li>下载来源：HearthstoneJSON 官方静态镜像（约 15 MB，仅需下载一次）。</li>
                      <li>下载完成后自动写入本地缓存，并生成环境卡组中英对照词典。</li>
                    </ul>
                  </div>
                )}

                <div className="flex items-center justify-between gap-2.5 pt-1">
                  <button
                    type="button"
                    disabled={syncingOnboardingDb}
                    onClick={() =>
                      isCardDbReady ? handleOnboardingSyncCardDb() : setOnboardingStep(2)
                    }
                    className="apple-btn-secondary rounded-xl px-3.5 py-2 text-xs font-medium"
                  >
                    {isCardDbReady ? "重新同步" : "稍后再说"}
                  </button>
                  {isCardDbReady ? (
                    <button
                      type="button"
                      onClick={() => setOnboardingStep(2)}
                      className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold"
                    >
                      下一步
                      <ArrowRight className="h-3.5 w-3.5" />
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={syncingOnboardingDb}
                      onClick={handleOnboardingSyncCardDb}
                      className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold disabled:opacity-60"
                    >
                      <Download className="h-3.5 w-3.5" />
                      {syncingOnboardingDb
                        ? "下载中..."
                        : onboardingDbError
                          ? "重试下载"
                          : "立即下载卡牌数据"}
                    </button>
                  )}
                </div>
              </>
            ) : (
              <>
                <div className="flex items-start gap-3">
                  <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl bg-rose-500/12 text-rose-500">
                    <Film className="h-5 w-5" />
                  </div>
                  <div className="space-y-1">
                    <h2 className="text-base font-bold text-[var(--text-primary)]">
                      是否开启自动对局录屏？
                    </h2>
                    <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                      开启后，每场炉石对局会自动录制纯净游戏画面（不含记牌器浮窗），并生成回合时间轴供战绩回看复盘。
                    </p>
                  </div>
                </div>

                <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3.5 space-y-1.5 text-xs text-amber-800 dark:text-amber-200">
                  <div className="flex items-center gap-1.5 font-semibold">
                    <AlertTriangle className="h-4 w-4 shrink-0 text-amber-500" />
                    性能与资源提示
                  </div>
                  <ul className="list-disc pl-4 space-y-1 text-[11px] leading-relaxed opacity-90">
                    <li>
                      自动录屏会额外占用一定的 <strong>GPU / CPU 视频编码资源</strong>，低配或轻薄本开启后可能略微影响游戏帧率。
                    </li>
                    <li>
                      录像文件会占用本地磁盘空间（默认自动循环保留最近 10 局，可在设置中调整画质或上限）。
                    </li>
                    <li>默认保持关闭，你随时可以在「系统设置 → 对局录屏与回放」中手动开启或关闭。</li>
                  </ul>
                </div>

                <div className="flex items-center justify-between gap-2.5 pt-1">
                  <button
                    type="button"
                    disabled={savingRecordingChoice}
                    onClick={() => setOnboardingStep(1)}
                    className="text-xs text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition px-1"
                  >
                    ← 上一步
                  </button>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      disabled={savingRecordingChoice}
                      onClick={() => handleRecordingOnboardingChoice(false)}
                      className="apple-btn-secondary rounded-xl px-4 py-2 text-xs font-medium"
                    >
                      暂不开启（保持关闭）
                    </button>
                    <button
                      type="button"
                      disabled={savingRecordingChoice}
                      onClick={() => handleRecordingOnboardingChoice(true)}
                      className="apple-btn-primary rounded-xl px-4 py-2 text-xs font-semibold"
                    >
                      开启自动录屏
                    </button>
                  </div>
                </div>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
};

export default App;
