import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AiAdvisorConnectionResult,
  AiAdvisorLiveResponse,
  AppSettings,
  BnetAccount,
  BnetPathDetectResult,
  BnetStatusSnapshot,
  BnetSwitchResult,
  CardDbStatus,
  CardDetailResult,
  CardFacetOptions,
  CardInfo,
  CardPageResult,
  CardQueryFilter,
  CounterDefinition,
  CursorPosEvent,
  DailyReportOverview,
  Deck,
  DecodedDeckPreview,
  DiscoverPoolPreview,
  FfmpegDetectResult,
  FpsMetrics,
  GameStateSnapshot,
  GameSummary,
  HearthPilotEnvCheck,
  HearthPilotState,
  LogConfigStatus,
  MatchAiReview,
  MatchPageResult,
  MatchQueryFilter,
  MatchRecord,
  MatchStatsOverview,
  MetaActionToast,
  MetaManifestResponse,
  MetaSliceResponse,
  MouseWheelEvent,
  MulliganGuide,
  MulliganLookupResult,
  RecorderStatus,
  RecordingInfo,
  RecordingListItem,
  RecordingStorageSummary,
  ResolvedDeckCard,
  ReviewableMatchItem,
} from "../types/tracker";

// All windows use the revision committed by SQLite. Within a window keep
// writes in gesture order, even when a command awaits backend work.
let latestSettings: AppSettings | undefined;
let settingsTail = Promise.resolve();

function newest(value: AppSettings) {
  if (!latestSettings || value.revision >= latestSettings.revision) latestSettings = value;
  return latestSettings;
}

function writeSettings(send: () => Promise<AppSettings>) {
  const result = settingsTail.then(send).then(newest);
  settingsTail = result.then(() => {}, () => {
    window.dispatchEvent(new Event("hearthlens-settings-error"));
  });
  return result;
}

export const api = {
  decodeDeckPreview: (rawText: string) =>
    invoke<DecodedDeckPreview>("decode_deck_preview", { rawText }),
  importDeck: (rawText: string, customName?: string) =>
    invoke<Deck>("import_deck", { rawText, customName: customName || null }),
  listDecks: () => invoke<Deck[]>("list_decks"),
  resolveDeckCards: (deckId: string) =>
    invoke<ResolvedDeckCard[]>("resolve_deck_cards", { deckId }),
  deleteDeck: (id: string) => invoke<void>("delete_deck", { id }),
  setActiveDeck: (deckId: string | null) =>
    invoke<void>("set_active_deck", { deckId }),

  getGameSummary: () => invoke<GameSummary>("get_game_summary"),
  getGameState: () => invoke<GameStateSnapshot>("get_game_state"),
  listMatches: (limit = 100) => invoke<MatchRecord[]>("list_matches", { limit }),
  queryMatches: (filter: MatchQueryFilter) =>
    invoke<MatchPageResult>("query_matches", { filter }),
  listRecordingsWithMatch: () =>
    invoke<RecordingListItem[]>("list_recordings_with_match"),
  deleteMatch: (id: string, deleteRecording = false) =>
    invoke<void>("delete_match", { id, deleteRecording }),
  getMatchStats: (gameFormat?: string | null) =>
    invoke<MatchStatsOverview>("get_match_stats", { gameFormat: gameFormat ?? null }),
  getDailyReport: (days = 14, gameFormat?: string | null) =>
    invoke<DailyReportOverview>("get_daily_report", {
      days,
      gameFormat: gameFormat ?? null,
    }),

  getPendingWarning: () => invoke<string | null>("get_pending_warning"),
  getSettings: () => invoke<AppSettings>("get_settings").then(newest),
  listCounterDefinitions: () =>
    invoke<CounterDefinition[]>("list_counter_definitions"),
  patchSettings: (
    patch: Omit<Partial<AppSettings>, "layout"> & {
      layout?: Partial<AppSettings["layout"]>;
    }
  ) => writeSettings(() => invoke<AppSettings>("patch_settings", { patch })),
  manageOverlayProfile: (action: "save" | "replace" | "apply" | "delete", name: string) =>
    writeSettings(() => invoke<AppSettings>("manage_overlay_profile", { action, name })),
  saveSettings: (settings: AppSettings) =>
    writeSettings(() => invoke<AppSettings>("save_settings", { settings })),
  getOverlayVisible: () => invoke<boolean>("get_overlay_visible"),
  setOverlayVisible: (visible: boolean) =>
    invoke<boolean>("set_overlay_visible", { visible }),
  isHearthstoneRunning: () => invoke<boolean>("is_hearthstone_running"),
  setOverlayLocked: (locked: boolean) =>
    writeSettings(() => invoke<AppSettings>("set_overlay_locked", { locked })),
  setOverlayInteractive: (interactive: boolean) =>
    invoke<void>("set_overlay_interactive", { interactive }),
  openMainTab: (tab: string) => invoke<void>("open_main_tab", { tab }),
  copyToClipboard: (text: string) =>
    invoke<void>("copy_to_clipboard", { text }),

  getCardDbStatus: () => invoke<CardDbStatus>("get_card_db_status"),
  syncCardDb: (locale?: string) =>
    invoke<CardDbStatus>("sync_card_db", { locale: locale || null }),
  getCardArtPath: (cardId: string, kind: "tile" | "render") =>
    invoke<string>("get_card_art_path", { cardId, kind }),
  getRelatedCards: (cardId: string) =>
    invoke<CardInfo[]>("get_related_cards", { cardId }),
  queryDiscoverPool: (
    cardId: string,
    heroClass?: string | null,
    gameFormat?: string | null
  ) =>
    invoke<DiscoverPoolPreview | null>("query_discover_pool_cmd", {
      cardId,
      heroClass: heroClass ?? null,
      gameFormat: gameFormat ?? null,
    }),
  queryCards: (filter: CardQueryFilter) =>
    invoke<CardPageResult>("query_cards", { filter }),
  getCardFacets: (format?: string | null, includeUncollectible = false) =>
    invoke<CardFacetOptions>("get_card_facets", {
      format: format ?? null,
      includeUncollectible,
    }),
  getCardDetail: (cardId: string, gameFormat?: string | null) =>
    invoke<CardDetailResult>("get_card_detail", {
      cardId,
      gameFormat: gameFormat ?? null,
    }),

  getLogConfigStatus: () => invoke<LogConfigStatus>("get_log_config_status"),
  applyLogConfig: () => invoke<LogConfigStatus>("apply_log_config"),

  getMetaCloudManifest: () => invoke<MetaManifestResponse>("get_meta_cloud_manifest"),
  refreshMetaCloudManifest: () => invoke<MetaManifestResponse>("refresh_meta_cloud_manifest"),
  getMetaCloudSlice: (sliceKey: string) =>
    invoke<MetaSliceResponse>("get_meta_cloud_slice", { sliceKey }),
  refreshMetaCloudSlice: (sliceKey: string) =>
    invoke<MetaSliceResponse>("refresh_meta_cloud_slice", { sliceKey }),
  metaCopyDeck: (deckCode: string, name?: string | null) =>
    invoke<MetaActionToast>("meta_copy_deck", { deckCode, name: name ?? null }),
  metaImportDeck: (deckCode: string, name?: string | null, setActive = false) =>
    invoke<MetaActionToast>("meta_import_deck", {
      deckCode,
      name: name ?? null,
      setActive,
    }),
  linkDeckHsguru: (deckId: string, rawInput: string) =>
    invoke<Deck>("link_deck_hsguru", { deckId, rawInput }),
  syncDeckMulligan: (deckId: string, includeCoinSplits = true, rankBracket?: string | null) =>
    invoke<MulliganGuide[]>("sync_deck_mulligan", {
      deckId,
      includeCoinSplits,
      rankBracket: rankBracket ?? null,
    }),
  setMulliganRank: (rankBracket: string) =>
    writeSettings(() => invoke<AppSettings>("set_mulligan_rank", { rankBracket })),
  lookupMulliganGuide: (
    deckId: string,
    options?: {
      formatOverride?: number | null;
      rankBracket?: string | null;
      coinMode?: "all" | "first" | "coin";
      opponentClass?: string;
    }
  ) =>
    invoke<MulliganLookupResult>("lookup_mulligan_guide", {
      deckId,
      formatOverride: options?.formatOverride ?? null,
      rankBracket: options?.rankBracket ?? null,
      coinMode: options?.coinMode ?? "all",
      opponentClass: options?.opponentClass ?? "ALL",
    }),
  listDeckMulliganGuides: (deckId: string, rankBracket?: string | null) =>
    invoke<MulliganGuide[]>("list_deck_mulligan_guides", {
      deckId,
      rankBracket: rankBracket ?? null,
    }),

  getBnetStatus: () => invoke<BnetStatusSnapshot>("get_bnet_status"),
  listBnetAccounts: () => invoke<BnetAccount[]>("list_bnet_accounts"),
  saveCurrentBnetAccount: (options?: {
    displayName?: string | null;
    remark?: string | null;
    closeBnetFirst?: boolean;
  }) =>
    invoke<BnetAccount>("save_current_bnet_account", {
      displayName: options?.displayName ?? null,
      remark: options?.remark ?? null,
      closeBnetFirst: options?.closeBnetFirst ?? true,
    }),
  switchBnetAccount: (accountId: string, forceIfHsRunning = false) =>
    invoke<BnetSwitchResult>("switch_bnet_account", {
      accountId,
      forceIfHsRunning,
    }),
  loginNewBnetAccount: (forceIfHsRunning = false) =>
    invoke<BnetSwitchResult>("login_new_bnet_account", {
      forceIfHsRunning,
    }),
  updateBnetAccount: (
    accountId: string,
    displayName: string | null,
    remark?: string | null,
    region?: string | null
  ) =>
    invoke<BnetAccount>("update_bnet_account", {
      accountId,
      displayName,
      remark: remark ?? null,
      region: region ?? null,
    }),
  deleteBnetAccount: (accountId: string) =>
    invoke<void>("delete_bnet_account", { accountId }),
  detectBnetPath: (customPath?: string | null) =>
    invoke<BnetPathDetectResult>("detect_bnet_path", {
      customPath: customPath ?? null,
    }),
  launchBnetClient: () => invoke<void>("launch_bnet_client"),

  getRecorderStatus: () => invoke<RecorderStatus>("get_recorder_status"),
  getFpsMetrics: () => invoke<FpsMetrics>("get_fps_metrics"),
  getRecordingStorageSummary: () =>
    invoke<RecordingStorageSummary>("get_recording_storage_summary"),
  toggleRecordingPin: (recordingId: string, pinned: boolean) =>
    invoke<RecordingInfo>("toggle_recording_pin", { recordingId, pinned }),
  deleteRecording: (recordingId: string) =>
    invoke<void>("delete_recording", { recordingId }),
  openRecordingFolder: (recordingId: string) =>
    invoke<void>("open_recording_folder", { recordingId }),
  openRecordingsRoot: () => invoke<void>("open_recordings_root"),
  writeFrontendLog: (level: "DEBUG" | "INFO" | "WARN" | "ERROR", source: string, message: string) =>
    invoke<void>("write_frontend_log", { level, source, message }).catch(() => {}),
  getAppLogPath: () => invoke<string>("get_app_log_path"),
  openLogsFolder: () => invoke<void>("open_logs_folder"),
  compressRecording: (recordingId: string) =>
    invoke<RecordingInfo>("compress_recording", { recordingId }),
  detectFfmpegPath: (customPath?: string) =>
    invoke<FfmpegDetectResult>("detect_ffmpeg_path", { customPath: customPath ?? null }),

  getHearthPilotState: () => invoke<HearthPilotState>("get_hearthpilot_state"),
  checkHearthPilotEnv: (
    rootDir: string,
    pythonPath?: string | null,
    device?: string | null
  ) =>
    invoke<HearthPilotEnvCheck>("check_hearthpilot_env", {
      rootDir,
      pythonPath: pythonPath ?? null,
      device: device ?? null,
    }),
  hearthPilotAction: (
    action: "advise" | "winrate" | "select_profile" | "restart" | "test_connection" | "replay_file",
    value?: string | null
  ) => invoke<HearthPilotState>("hearthpilot_action", { action, value: value ?? null }),
  pickLocalPath: (mode: "folder" | "python" | "log_file", initialDir?: string | null) =>
    invoke<string | null>("pick_local_path_cmd", {
      mode,
      initialDir: initialDir ?? null,
    }),
  openPluginUrl: (url: string) => invoke<void>("open_plugin_url_cmd", { url }),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),

  testAiAdvisorConnection: (baseUrl: string, apiKey: string, model?: string | null) =>
    invoke<AiAdvisorConnectionResult>("test_ai_advisor_connection", {
      baseUrl,
      apiKey,
      model: model || null,
    }),
  askAiAdvisorLive: () => invoke<AiAdvisorLiveResponse>("ask_ai_advisor_live"),
  cancelAiAdvisorLive: () => invoke<void>("cancel_ai_advisor_live"),
  cancelAiAdvisorReview: (matchId?: string | null) =>
    invoke<void>("cancel_ai_advisor_review", { matchId: matchId ?? null }),
  generateMatchAiReview: (matchId: string, force = false) =>
    invoke<MatchAiReview>("generate_match_ai_review", { matchId, force }),
  getMatchAiReview: (matchId: string) =>
    invoke<MatchAiReview | null>("get_match_ai_review", { matchId }),
  listReviewableMatches: (limit = 5) =>
    invoke<ReviewableMatchItem[]>("list_reviewable_matches", { limit }),
};

export function installFrontendErrorLogging(windowTag: string): void {
  window.addEventListener("error", (ev) => {
    const msg = `Uncaught error at line ${ev.lineno}, column ${ev.colno}`;
    void api.writeFrontendLog("ERROR", `${windowTag}-error`, msg);
  });
  window.addEventListener("unhandledrejection", () => {
    void api.writeFrontendLog("ERROR", `${windowTag}-rejection`, "Unhandled rejection");
  });
}

export const events = {
  onGameSummary: (cb: (summary: GameSummary) => void): Promise<UnlistenFn> =>
    listen<GameSummary>("game-summary-updated", (e) => cb(e.payload), { target: "main" }),
  onGameState: (cb: (snap: GameStateSnapshot) => void): Promise<UnlistenFn> =>
    listen<GameStateSnapshot>("game-state-updated", (e) => cb(e.payload), { target: "overlay" }),
  onDecksUpdated: (cb: () => void): Promise<UnlistenFn> =>
    listen("decks-updated", () => cb()),
  onMatchesUpdated: (cb: () => void): Promise<UnlistenFn> =>
    listen("matches-updated", () => cb()),
  onSettingsUpdated: (cb: (s: AppSettings) => void): Promise<UnlistenFn> =>
    listen<AppSettings>("overlay-settings-updated", (e) => {
      if (newest(e.payload) === e.payload) cb(e.payload);
    }),
  onPendingWarning: (cb: (message: string | null) => void): Promise<UnlistenFn> =>
    listen<string | null>("pending-warning", (e) => cb(e.payload), { target: "main" }),
  onCursorPos: (cb: (pos: CursorPosEvent) => void): Promise<UnlistenFn> =>
    listen<CursorPosEvent>("overlay-cursor-pos", (e) => cb(e.payload)),
  onMouseWheel: (cb: (ev: MouseWheelEvent) => void): Promise<UnlistenFn> =>
    listen<MouseWheelEvent>("overlay-mouse-wheel", (e) => cb(e.payload)),
  onClipboardDeck: (cb: (preview: DecodedDeckPreview) => void): Promise<UnlistenFn> =>
    listen<DecodedDeckPreview>("clipboard-deck-detected", (e) => cb(e.payload)),
  onCardDbUpdated: (cb: (status: CardDbStatus) => void): Promise<UnlistenFn> =>
    listen<CardDbStatus>("card-db-updated", (e) => cb(e.payload)),
  onOverlayVisibilityChanged: (cb: (visible: boolean) => void): Promise<UnlistenFn> =>
    listen<boolean>("overlay-visibility-changed", (e) => cb(e.payload)),
  onHearthstoneRunningChanged: (cb: (running: boolean) => void): Promise<UnlistenFn> =>
    listen<boolean>("hearthstone-running-changed", (e) => cb(e.payload)),
  onRecorderStatus: (cb: (status: RecorderStatus) => void): Promise<UnlistenFn> =>
    listen<RecorderStatus>("recorder-status-updated", (e) => cb(e.payload)),
  onFpsMetrics: (cb: (metrics: FpsMetrics) => void): Promise<UnlistenFn> =>
    listen<FpsMetrics>("fps-metrics-updated", (e) => cb(e.payload)),
  onMetaActionToast: (cb: (toast: MetaActionToast) => void): Promise<UnlistenFn> =>
    listen<MetaActionToast>("meta-action-toast", (e) => cb(e.payload)),
  onMulliganGuideUpdated: (cb: (guide: MulliganGuide) => void): Promise<UnlistenFn> =>
    listen<MulliganGuide>("mulligan-guide-updated", (e) => cb(e.payload)),
  onBnetAccountsUpdated: (cb: () => void): Promise<UnlistenFn> =>
    listen("bnet-accounts-updated", () => cb()),
  onNavigateMainTab: (cb: (tab: string) => void): Promise<UnlistenFn> =>
    listen<string>("navigate-main-tab", (e) => cb(e.payload), { target: "main" }),
  onHearthPilotState: (cb: (state: HearthPilotState) => void): Promise<UnlistenFn> =>
    listen<HearthPilotState>("hearthpilot-state-updated", (e) => cb(e.payload)),
};

export function recordingStreamUrl(recordingId: string): string {
  // Tauri v2 on Windows maps custom URI schemes to http://<scheme>.localhost/<path>
  return `http://hsreplay.localhost/${encodeURIComponent(recordingId)}`;
}
