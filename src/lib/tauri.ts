import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  CardDbStatus,
  CardInfo,
  CursorPosEvent,
  DailyReportOverview,
  Deck,
  DecodedDeckPreview,
  DiscoverPoolPreview,
  FfmpegDetectResult,
  FpsMetrics,
  GameStateSnapshot,
  LogConfigStatus,
  MatchRecord,
  MatchStatsOverview,
  MetaActionToast,
  MetaBrowserStatus,
  MetaDecksSnapshot,
  MetaTierSnapshot,
  MouseWheelEvent,
  RecorderStatus,
  RecordingInfo,
  RecordingStorageSummary,
  ResolvedDeckCard,
} from "../types/tracker";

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
    invoke<GameStateSnapshot>("set_active_deck", { deckId }),

  getGameState: () => invoke<GameStateSnapshot>("get_game_state"),
  listMatches: (limit = 100) => invoke<MatchRecord[]>("list_matches", { limit }),
  deleteMatch: (id: string) => invoke<void>("delete_match", { id }),
  getMatchStats: (gameFormat?: string | null) =>
    invoke<MatchStatsOverview>("get_match_stats", { gameFormat: gameFormat ?? null }),
  getDailyReport: (days = 14, gameFormat?: string | null) =>
    invoke<DailyReportOverview>("get_daily_report", {
      days,
      gameFormat: gameFormat ?? null,
    }),

  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) =>
    invoke<AppSettings>("save_settings", { settings }),
  getOverlayVisible: () => invoke<boolean>("get_overlay_visible"),
  setOverlayVisible: (visible: boolean) =>
    invoke<boolean>("set_overlay_visible", { visible }),
  isHearthstoneRunning: () => invoke<boolean>("is_hearthstone_running"),
  setOverlayLocked: (locked: boolean) =>
    invoke<AppSettings>("set_overlay_locked", { locked }),
  setOverlayInteractive: (interactive: boolean) =>
    invoke<void>("set_overlay_interactive", { interactive }),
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

  getLogConfigStatus: () => invoke<LogConfigStatus>("get_log_config_status"),
  applyLogConfig: () => invoke<LogConfigStatus>("apply_log_config"),

  metaBrowserSync: (
    visible: boolean,
    x: number,
    y: number,
    width: number,
    height: number,
    ensureLoaded = false
  ) =>
    invoke<MetaBrowserStatus>("meta_browser_sync", {
      visible,
      x,
      y,
      width,
      height,
      ensureLoaded,
    }),
  getMetaDecks: () => invoke<MetaDecksSnapshot>("get_meta_decks"),
  getMetaTiers: () => invoke<MetaTierSnapshot>("get_meta_tiers"),
  metaCopyDeck: (deckCode: string, name?: string | null) =>
    invoke<MetaActionToast>("meta_copy_deck", { deckCode, name: name ?? null }),
  metaImportDeck: (deckCode: string, name?: string | null, setActive = false) =>
    invoke<MetaActionToast>("meta_import_deck", {
      deckCode,
      name: name ?? null,
      setActive,
    }),
  metaBrowserNavigate: (url: string) =>
    invoke<MetaBrowserStatus>("meta_browser_navigate", { url }),
  metaBrowserEvalAction: (
    action: "back" | "forward" | "reload" | "extract" | "sync_config" | "sync_dict"
  ) => invoke<MetaBrowserStatus>("meta_browser_eval_action", { action }),
  metaBrowserDestroy: () => invoke<MetaBrowserStatus>("meta_browser_destroy"),
  metaBrowserOpenExternal: () => invoke<void>("meta_browser_open_external"),
  metaBrowserStatus: () => invoke<MetaBrowserStatus>("meta_browser_status"),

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
  compressRecording: (recordingId: string) =>
    invoke<RecordingInfo>("compress_recording", { recordingId }),
  detectFfmpegPath: (customPath?: string) =>
    invoke<FfmpegDetectResult>("detect_ffmpeg_path", { customPath: customPath ?? null }),
};

export const events = {
  onGameState: (cb: (snap: GameStateSnapshot) => void): Promise<UnlistenFn> =>
    listen<GameStateSnapshot>("game-state-updated", (e) => cb(e.payload)),
  onDecksUpdated: (cb: () => void): Promise<UnlistenFn> =>
    listen("decks-updated", () => cb()),
  onMatchesUpdated: (cb: () => void): Promise<UnlistenFn> =>
    listen("matches-updated", () => cb()),
  onSettingsUpdated: (cb: (s: AppSettings) => void): Promise<UnlistenFn> =>
    listen<AppSettings>("overlay-settings-updated", (e) => cb(e.payload)),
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
  onMetaUrlChanged: (cb: (url: string) => void): Promise<UnlistenFn> =>
    listen<string>("meta-url-changed", (e) => cb(e.payload)),
  onMetaDecksUpdated: (cb: (snap: MetaDecksSnapshot) => void): Promise<UnlistenFn> =>
    listen<MetaDecksSnapshot>("meta-decks-updated", (e) => cb(e.payload)),
  onMetaTiersUpdated: (cb: (snap: MetaTierSnapshot) => void): Promise<UnlistenFn> =>
    listen<MetaTierSnapshot>("meta-tiers-updated", (e) => cb(e.payload)),
  onMetaCfState: (cb: (active: boolean) => void): Promise<UnlistenFn> =>
    listen<boolean>("meta-cf-state", (e) => cb(e.payload)),
};

export function recordingStreamUrl(recordingId: string): string {
  // Tauri v2 on Windows maps custom URI schemes to http://<scheme>.localhost/<path>
  return `http://hsreplay.localhost/${encodeURIComponent(recordingId)}`;
}
