export interface DeckCardEntry {
  dbfId: number;
  count: number;
  sideboardOwner?: number | null;
}

export interface Deck {
  id: string;
  name: string;
  heroClass: string;
  format: number; // 1: Wild, 2: Standard
  deckCode: string;
  cards: DeckCardEntry[];
  createdAt: number;
  updatedAt: number;
  hsguruDeckId?: string | null;
  hsguruArchetype?: string | null;
}

export interface RuneCost {
  blood: number;
  frost: number;
  unholy: number;
}

export interface CardInfo {
  dbfId: number;
  cardId: string;
  name: string;
  cost: number;
  cardClass: string;
  rarity: string;
  cardType: string;
  text: string;
  attack?: number | null;
  health?: number | null;
  durability?: number | null;
  armor?: number | null;
  set: string;
  mechanics: string[];
  collectible: boolean;
  spellSchool?: string | null;
  races?: string[];
  classes?: string[];
  referencedTags?: string[];
  flavor?: string | null;
  artist?: string | null;
  runeCost?: RuneCost | null;
}

export type CardBrowserFormat = "standard" | "wild";
export type CardBrowserSortBy = "cost" | "attack" | "health" | "name" | "rarity";
export type CardBrowserSortDir = "asc" | "desc";

export interface CardBrowserItem extends CardInfo {
  englishName?: string | null;
  isStandard: boolean;
  setNameZh: string;
}

export interface CardQueryFilter {
  format?: CardBrowserFormat;
  includeUncollectible?: boolean;
  search?: string;
  classes?: string[];
  costs?: number[];
  sets?: string[];
  rarities?: string[];
  cardTypes?: string[];
  races?: string[];
  spellSchools?: string[];
  mechanics?: string[];
  runes?: string[];
  attackMin?: number | null;
  attackMax?: number | null;
  healthMin?: number | null;
  healthMax?: number | null;
  sortBy?: CardBrowserSortBy;
  sortDir?: CardBrowserSortDir;
  page?: number;
  pageSize?: number;
}

export interface CardPageResult {
  items: CardBrowserItem[];
  total: number;
  page: number;
  pageSize: number;
  totalPages: number;
}

export interface CardSetFacet {
  code: string;
  labelZh: string;
  isStandard: boolean;
  count: number;
}

export interface CardFacetBucket {
  code: string;
  labelZh: string;
  count: number;
}

export interface CardFacetOptions {
  totalInScope: number;
  sets: CardSetFacet[];
  races: CardFacetBucket[];
  spellSchools: CardFacetBucket[];
  mechanics: CardFacetBucket[];
  rarities: CardFacetBucket[];
  cardTypes: CardFacetBucket[];
}

export interface CardDetailResult {
  card: CardBrowserItem;
  relatedCards: CardBrowserItem[];
  discoverPool?: DiscoverPoolPreview | null;
}

export interface ResolvedDeckCard {
  isCoin?: boolean;
  dbfId: number;
  cardId: string;
  name: string;
  cost: number;
  rarity: string;
  cardClass: string;
  count: number;
  remaining: number;
  generated: boolean;
  text: string;
  attack?: number | null;
  health?: number | null;
  spellSchool?: string | null;
  races?: string[];
  mechanics?: string[];
}

export interface DecodedDeckPreview {
  format: number;
  heroDbfId: number;
  heroClass: string;
  deckCode: string;
  cards: DeckCardEntry[];
  resolvedCards: ResolvedDeckCard[];
  totalCards: number;
  suggestedName: string;
}

export interface OpponentHandCard {
  entityId: number;
  zonePosition: number;
  turnAcquired: number;
  isMulligan: boolean;
  isCoin: boolean;
  isGenerated: boolean;
  creatorName?: string | null;
  creatorCardId?: string | null;
  originKind?: string;
  revealedCardId?: string | null;
  revealedName?: string | null;
  cost?: number | null;
  baseCost?: number | null;
  currentCost?: number | null;
  buffAttack?: number;
  buffHealth?: number;
  enchantmentNames?: string[];
  isBuffed?: boolean;
}

export interface DuplicateCardEntry {
  cardId: string;
  name: string;
  count: number;
  isGenerated: boolean;
}

export interface DeckStatusSummary {
  isHighlanderDeck: boolean;
  hasDuplicates: boolean;
  duplicates: DuplicateCardEntry[];
}

export interface GraveyardSnapshot {
  deadMinions: ResolvedDeckCard[];
  castSpells: ResolvedDeckCard[];
  discardedCards: ResolvedDeckCard[];
  burnedCards: ResolvedDeckCard[];
}

export interface SideboardGroup {
  ownerDbfId: number;
  ownerCardId: string;
  ownerName: string;
  cards: ResolvedDeckCard[];
}

export interface CounterDefinition {
  id: string;
  label: string;
  category: string;
  categoryLabel: string;
  description: string;
}

export interface MechanicCounter {
  id: string;
  label: string;
  value: string;
  subText?: string | null;
  tone: "neutral" | "active" | "warning" | "emerald" | "purple" | string;
  details: string[];
}

export interface DiscoverPoolPreview {
  sourceCardId: string;
  sourceName: string;
  ruleLabel: string;
  totalCount: number;
  hitRatePercent: number;
  isDiscover: boolean;
  isStandardPool: boolean;
  candidates: CardInfo[];
}

export interface SecretCandidate {
  cardId: string;
  dbfId: number;
  name: string;
  cost: number;
  text: string;
  excluded: boolean;
  excludeReason?: string | null;
}

export interface ActiveSecretGroup {
  entityId: number;
  heroClass: string;
  turnPlayed: number;
  candidates: SecretCandidate[];
}

export type GameSummary = Pick<
  GameStateSnapshot, "phase" | "turn" | "inGame" | "activeDeckId" | "suggestedDeckId" | "suggestedDeckName"
>;

export interface GameStateSnapshot {
  inGame: boolean;
  scene: string;
  phase: "IDLE" | "MULLIGAN" | "PLAYING";
  gameFormat: string;
  turn: number;
  isPlayerTurn: boolean;
  wentFirst?: boolean;
  turnSecondsRemaining: number;
  turnDuration: number;
  playerName: string;
  opponentName: string;
  playerClass: string;
  opponentClass: string;
  activeDeckId?: string | null;
  activeDeckName?: string | null;
  suggestedDeckId?: string | null;
  suggestedDeckName?: string | null;
  playerDeck: ResolvedDeckCard[];
  playerHand: ResolvedDeckCard[];
  playerPlayed: ResolvedDeckCard[];
  playerDeckCount: number;
  playerHandCount: number;
  playerFatigue: number;
  drawProbOne: number;
  drawProbTwo: number;
  opponentPlayed: ResolvedDeckCard[];
  opponentHand: OpponentHandCard[];
  opponentKnownDeck?: ResolvedDeckCard[];
  opponentDeckCount: number;
  opponentFatigue: number;
  playerBoardAttack: number;
  playerReadyAttack: number;
  opponentBoardAttack: number;
  opponentReadyAttack?: number;
  activeSecrets: ActiveSecretGroup[];
  lastEvent: string;
  deckStatus?: DeckStatusSummary;
  playerDeckTop?: ResolvedDeckCard[];
  playerDeckBottom?: ResolvedDeckCard[];
  opponentDeckTop?: ResolvedDeckCard[];
  playerGraveyard?: GraveyardSnapshot;
  opponentGraveyard?: GraveyardSnapshot;
  playerSideboards?: SideboardGroup[];
  playerCounters?: MechanicCounter[];
  opponentCounters?: MechanicCounter[];
  activeDiscoverPool?: DiscoverPoolPreview | null;
  localMulliganDone?: boolean;
}

export interface TurnMarker {
  turn: number;
  phase: "MULLIGAN" | "PLAYING" | string;
  isPlayerTurn: boolean;
  offsetSec: number;
  label: string;
}

export interface RecordingInfo {
  id: string;
  matchId?: string | null;
  filePath: string;
  fileSizeBytes: number;
  durationSec: number;
  width: number;
  height: number;
  fps: number;
  hasAudio: boolean;
  pinned: boolean;
  compressed: boolean;
  markers: TurnMarker[];
  createdAt: number;
}

export interface RecorderStatus {
  recording: boolean;
  activeFile?: string | null;
  elapsedSec: number;
  hasAudio: boolean;
  width: number;
  height: number;
  fps: number;
  codec?: string;
  zeroCopy?: boolean;
  lastError?: string | null;
  compressingId?: string | null;
}

export interface FpsMetrics {
  monitoring: boolean;
  recording: boolean;
  gameFps: number;
  low1Fps: number;
  encodeFps: number;
  droppedFrames: number;
}

export interface RecordingStorageSummary {
  totalCount: number;
  pinnedCount: number;
  totalBytes: number;
  effectiveDir: string;
}

export interface FfmpegDetectResult {
  found: boolean;
  resolvedPath?: string | null;
  version?: string | null;
}

export interface MatchQueryFilter {
  gameFormat?: string | null;
  deckId?: string | null;
  deckName?: string | null;
  result?: string | null;
  sinceTs?: number | null;
  opponentClass?: string | null;
  wentFirst?: boolean | null;
  page?: number;
  pageSize?: number;
}

export interface MatchDeckOption {
  key: string;
  deckId?: string | null;
  label: string;
  playerClass: string;
  count: number;
}

export interface MatchupBreakdown {
  opponentClass: string;
  games: number;
  wins: number;
  losses: number;
  firstGames: number;
  firstWins: number;
  durationSec: number;
}

export interface MatchPageResult {
  matchups: MatchupBreakdown[];
  items: MatchRecord[];
  totalCount: number;
  page: number;
  pageSize: number;
  totalPages: number;
  deckOptions: MatchDeckOption[];
}

export interface RecordingListItem {
  recording: RecordingInfo;
  matchResult?: string | null;
  gameFormat?: string | null;
  deckName?: string | null;
  playerClass?: string | null;
  opponentClass?: string | null;
  opponentName?: string | null;
  playedAt?: number | null;
}

export interface MatchRecord {
  hasReview?: boolean;
  hasTimeline?: boolean;
  id: string;
  deckId?: string | null;
  deckName?: string | null;
  playerClass: string;
  opponentClass: string;
  opponentName?: string | null;
  gameFormat: string;
  result: "WIN" | "LOSS" | "TIE";
  wentFirst: boolean;
  turns: number;
  durationSec: number;
  playedAt: number;
  recording?: RecordingInfo | null;
}

export interface ClassMatchupStat {
  opponentClass: string;
  wins: number;
  losses: number;
  ties: number;
  winRate: number;
}

export interface DeckStatSummary {
  deckId?: string | null;
  deckName: string;
  playerClass: string;
  wins: number;
  losses: number;
  ties: number;
  winRate: number;
  avgDurationSec?: number;
  totalDurationSec?: number;
  avgTurns?: number;
}

export interface FormatStatSummary {
  gameFormat: string;
  wins: number;
  losses: number;
  ties: number;
  winRate: number;
  avgDurationSec?: number;
  totalDurationSec?: number;
  avgTurns?: number;
}

export interface DurationSummary {
  totalDurationSec: number;
  avgDurationSec: number;
  avgWinDurationSec: number;
  avgLossDurationSec: number;
  avgTurns: number;
  avgSecPerTurn: number;
  fastestMatchSec: number;
  longestMatchSec: number;
}

export interface SessionSummary {
  todayGames: number;
  todayWins: number;
  todayLosses: number;
  todayTies: number;
  todayWinRate: number;
  todayDurationSec: number;
  todayAvgDurationSec: number;
  todayTopDeckName?: string | null;
  sessionGames: number;
  sessionWins: number;
  sessionLosses: number;
  sessionTies: number;
  sessionWinRate: number;
  sessionDurationSec: number;
  sessionStartedAt?: number | null;
  currentStreak: number;
  bestWinStreak: number;
  worstLossStreak: number;
}

export interface DailyReportItem {
  date: string;
  totalGames: number;
  wins: number;
  losses: number;
  ties: number;
  winRate: number;
  totalDurationSec: number;
  avgDurationSec: number;
  topDeckName?: string | null;
}

export interface HourlyStatItem {
  bucket: string;
  totalGames: number;
  wins: number;
  losses: number;
  winRate: number;
}

export interface DailyReportOverview {
  days: number;
  gameFormat: string;
  duration: DurationSummary;
  session: SessionSummary;
  daily: DailyReportItem[];
  byTimeBucket: HourlyStatItem[];
}

export interface MatchStatsOverview {
  totalGames: number;
  wins: number;
  losses: number;
  ties: number;
  winRate: number;
  firstWinRate: number;
  coinWinRate: number;
  byDeck: DeckStatSummary[];
  byOpponentClass: ClassMatchupStat[];
  byFormat: FormatStatSummary[];
}

export interface PanelPosition {
  x: number;
  y: number;
}

export interface OverlayLayout {
  playerDeck: PanelPosition;
  opponentPanel: PanelPosition;
  secretPanel: PanelPosition;
  turnTimer: PanelPosition;
  playerAttack?: PanelPosition;
  opponentAttack?: PanelPosition;
  recordingIndicator?: PanelPosition;
  fpsMonitor?: PanelPosition;
  playerCounters?: PanelPosition;
  opponentCounters?: PanelPosition;
  discoverPool?: PanelPosition;
  mulliganGuide?: PanelPosition;
  hearthpilotPanel?: PanelPosition;
  aiAdvisorPanel?: PanelPosition;
}

export type RecordingQuality = "ultra60" | "native60" | "1080p60";
export type RecordingCodec = "h264" | "hevc";

export type ThemeMode = "system" | "light" | "dark";
export type OverlayThemeMode = "dark" | "light" | "follow";

export interface AppSettings {
  favoriteDeckIds?: string[];
  layoutEpoch?: number;
  overlayProfiles?: Array<{
    name: string;
    layout: OverlayLayout;
    overlayTheme: OverlayThemeMode;
    overlayScale: number;
    overlayOpacity: number;
    overlayBlur: number;
  }>;
  revision: number;
  locale: string;
  themeMode?: ThemeMode;
  overlayTheme?: OverlayThemeMode;
  overlayScale: number;
  overlayOpacity: number;
  overlayBlur: number;
  overlayLocked: boolean;
  overlayPositionLocked?: boolean;
  clipboardWatch: boolean;
  autoFollowHearthstone: boolean;
  activeDeckId?: string | null;
  recordingEnabled: boolean;
  recordingPrompted?: boolean;
  recordingQuality: RecordingQuality;
  recordingCodec?: RecordingCodec;
  recordingMaxCount: number;
  recordingDir: string;
  ffmpegPath: string;
  fpsMonitorEnabled: boolean;
  fpsMonitorAlwaysVisible: boolean;
  showOpponentHandDetails?: boolean;
  showGraveyardTab?: boolean;
  showDeckOrder?: boolean;
  showHighlanderAlert?: boolean;
  showCounters?: boolean;
  disabledCounters?: string[];
  showDiscoverPool?: boolean;
  showRelatedCards?: boolean;
  showMulliganGuide?: boolean;
  mulliganRank?: MulliganRankBracket;
  metaApiBaseUrl?: string;
  bnetExePath?: string;
  bnetSyncRegion?: boolean;
  bnetMaskEmail?: boolean;
  hearthpilotEnabled?: boolean;
  hearthpilotRoot?: string;
  hearthpilotPythonPath?: string;
  hearthpilotDevice?: "auto" | "cuda" | "cpu" | string;
  aiAdvisorEnabled?: boolean;
  aiAdvisorBaseUrl?: string;
  aiAdvisorHasApiKey?: boolean;
  aiAdvisorApiKey?: string;
  aiAdvisorLiveModel?: string;
  aiAdvisorReviewModel?: string;
  aiAdvisorExtraPrompt?: string;
  aiAdvisorIncludeMeta?: boolean;
  layout: OverlayLayout;
}

export interface AiAdvisorConnectionResult {
  ok: boolean;
  latencyMs: number;
  model?: string | null;
  message: string;
}

export interface AiAdvisorLiveResponse {
  ok: boolean;
  cancelled?: boolean;
  content?: string;
  model?: string | null;
  latencyMs?: number;
  promptTokens?: number | null;
  completionTokens?: number | null;
  turn?: number;
  phase?: string;
  error?: string | null;
}

export interface MatchAiReview {
  matchId: string;
  model: string;
  reviewMarkdown: string;
  promptTokens?: number | null;
  completionTokens?: number | null;
  createdAt: number;
  cached?: boolean;
}

export interface ReviewableMatchItem {
  matchId: string;
  result: "WIN" | "LOSS" | "TIE" | string;
  playerClass: string;
  opponentClass: string;
  gameFormat: string;
  turns: number;
  playedAt: number;
  deckName?: string | null;
  wentFirst?: boolean;
  hasTimeline?: boolean;
  hasReview?: boolean;
}

export interface MetaActionToast {
  kind: "copy" | "import" | "error" | string;
  title: string;
  message: string;
  deckId?: string | null;
  deckName?: string | null;
}

export interface MetaCloudSlice {
  key: string;
  kind: "decks" | "meta" | string;
  format: number; // 1: Wild, 2: Standard
  rank: string;
  period: string;
  count?: number;
  updatedAt?: number;
  etag?: string | null;
  path: string;
}

export interface MetaCloudManifest {
  schemaVersion: number;
  source: string;
  dayKey: string;
  updatedAt: number;
  slices: MetaCloudSlice[];
}

export interface MetaManifestResponse {
  configured: boolean;
  baseUrl: string;
  defaultApiBaseUrl: string;
  logicalDayKey: string;
  manifest?: MetaCloudManifest | null;
  fromCache: boolean;
  stale: boolean;
  error?: string | null;
}

export interface MetaSliceResponse {
  sliceKey: string;
  kind: "decks" | "meta" | string;
  format: number;
  rank: string;
  period: string;
  configured: boolean;
  baseUrl: string;
  logicalDayKey: string;
  dayKey?: string | null;
  updatedAt?: number | null;
  sourceUrl?: string | null;
  fromCache: boolean;
  notModified: boolean;
  stale: boolean;
  error?: string | null;
  decks?: MetaDecksSnapshot | null;
  tiers?: MetaTierSnapshot | null;
}

export interface MetaDeckItem {
  id: string;
  deckCode: string;
  nameZh: string;
  rawName: string;
  heroClass: string;
  format: number; // 1: Wild, 2: Standard
  winrate?: number | null;
  games?: number | null;
  avgTurns?: number | null;
  dustCost: number;
  deckUrl?: string | null;
  hsguruDeckId?: string | null;
  hsguruArchetype?: string | null;
  totalCards: number;
  manaCurve: number[];
  cards: ResolvedDeckCard[];
  sideboards?: SideboardGroup[];
}

export interface MetaDecksSnapshot {
  sourceUrl: string;
  updatedAt: number;
  decks: MetaDeckItem[];
}

export interface MetaArchetypeItem {
  id: string;
  nameZh: string;
  rawName: string;
  heroClass: string;
  format: number; // 1: Wild, 2: Standard
  tier: string; // "T1" | "T2" | "T3" | "T4"
  winrate?: number | null;
  popularity?: number | null;
  games?: number | null;
  archetypeUrl?: string | null;
}

export interface MetaTierSnapshot {
  sourceUrl: string;
  format: number;
  updatedAt: number;
  archetypes: MetaArchetypeItem[];
}

export interface MulliganCardStat {
  dbfId: number;
  cardId: string;
  name: string;
  cost: number;
  mulliganImpact?: number | null;
  mulliganSamples: number;
  drawnImpact?: number | null;
  drawnSamples: number;
  notDrawnImpact?: number | null;
  notDrawnSamples: number;
  keptImpact?: number | null;
  keptSamples: number;
}

export type MulliganRankBracket =
  | "top_legend"
  | "top_5k"
  | "legend"
  | "diamond_4to1"
  | "diamond_to_legend"
  | "bronze_plat"
  | "all";

export interface MulliganGuide {
  sourceKey: string;
  deckIdNum?: string | null;
  archetype?: string | null;
  format: number; // 2: Standard, 1: Wild
  rankBracket?: MulliganRankBracket | string;
  coinMode: "all" | "first" | "coin" | string;
  opponentClass: string; // "ALL" | "HUNTER" | ...
  sourceUrl: string;
  cards: MulliganCardStat[];
  fetchedAt: number;
}

export interface MulliganLookupResult {
  guide?: MulliganGuide | null;
  exactMatch: boolean;
  refreshingMatchup: boolean;
  linkedSourceKey?: string | null;
  refreshState?: "idle" | "disabled" | string;
  refreshMessage?: string | null;
}

export interface BnetRegionInfo {
  region: string;
  loginAddress?: string | null;
  loginTassadar?: string | null;
}

export interface BnetAccount {
  id: string;
  accountEmail: string;
  displayName: string;
  remark?: string | null;
  region: string;
  loginAddress?: string | null;
  loginTassadar?: string | null;
  sortOrder: number;
  lastSwitchedAt?: number | null;
  createdAt: number;
  updatedAt: number;
  isCurrent: boolean;
}

export interface BnetPathDetectResult {
  found: boolean;
  resolvedPath?: string | null;
  source: "custom" | "running" | "registry" | "config" | "default" | "not_found" | string;
}

export interface BnetLiveState {
  configPath: string;
  configExists: boolean;
  currentEmail?: string | null;
  savedAccountNames: string[];
  currentRegion?: BnetRegionInfo | null;
}

export interface BnetStatusSnapshot {
  pathDetect: BnetPathDetectResult;
  liveState: BnetLiveState;
  bnetRunning: boolean;
  hearthstoneRunning: boolean;
  inGame: boolean;
  matchedAccountId?: string | null;
}

export interface BnetSwitchResult {
  switched: boolean;
  alreadyCurrent: boolean;
  launched: boolean;
  message: string;
  clearedCookieFiles: string[];
}

export interface LogConfigStatus {
  path: string;
  exists: boolean;
  configured: boolean;
  missingSections: string[];
  logsDir: string;
  latestLogFile?: string | null;
}

export interface CursorPosEvent {
  x: number;
  y: number;
  inside: boolean;
}

export interface MouseWheelEvent {
  x: number;
  y: number;
  delta: number;
}

export interface CardDbStatus {
  locale: string;
  cardCount: number;
  source: string;
  cacheDir: string;
}

export const FORMAT_META: Record<
  string,
  { zh: string; badge: string; bar: string; accent: string }
> = {
  STANDARD: {
    zh: "标准",
    badge: "bg-sky-500/15 text-sky-700 dark:text-sky-300 border-sky-500/30",
    bar: "bg-sky-500 dark:bg-sky-400",
    accent: "text-sky-700 dark:text-sky-300",
  },
  WILD: {
    zh: "狂野",
    badge: "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30",
    bar: "bg-amber-500 dark:bg-amber-400",
    accent: "text-amber-700 dark:text-amber-300",
  },
  CASUAL: {
    zh: "休闲",
    badge: "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30",
    bar: "bg-emerald-500 dark:bg-emerald-400",
    accent: "text-emerald-700 dark:text-emerald-300",
  },
  ARENA: {
    zh: "竞技场",
    badge: "bg-purple-500/15 text-purple-700 dark:text-purple-300 border-purple-500/30",
    bar: "bg-purple-500 dark:bg-purple-400",
    accent: "text-purple-700 dark:text-purple-300",
  },
  TWIST: {
    zh: "幻变",
    badge: "bg-indigo-500/15 text-indigo-700 dark:text-indigo-300 border-indigo-500/30",
    bar: "bg-indigo-500 dark:bg-indigo-400",
    accent: "text-indigo-700 dark:text-indigo-300",
  },
  BRAWL: {
    zh: "乱斗",
    badge: "bg-pink-500/15 text-pink-700 dark:text-pink-300 border-pink-500/30",
    bar: "bg-pink-500 dark:bg-pink-400",
    accent: "text-pink-700 dark:text-pink-300",
  },
  FRIENDLY: {
    zh: "好友",
    badge: "bg-teal-500/15 text-teal-700 dark:text-teal-300 border-teal-500/30",
    bar: "bg-teal-500 dark:bg-teal-400",
    accent: "text-teal-700 dark:text-teal-300",
  },
  PRACTICE: {
    zh: "练习",
    badge: "bg-zinc-500/15 text-zinc-700 dark:text-zinc-300 border-zinc-500/30",
    bar: "bg-zinc-500 dark:bg-zinc-400",
    accent: "text-zinc-700 dark:text-zinc-300",
  },
};

export function formatMetaOf(gameFormat?: string | null) {
  const key = (gameFormat || "STANDARD").toUpperCase();
  return (
    FORMAT_META[key] ?? {
      zh: key,
      badge: "bg-zinc-500/15 text-zinc-700 dark:text-zinc-300 border-zinc-500/30",
      bar: "bg-zinc-500 dark:bg-zinc-400",
      accent: "text-zinc-700 dark:text-zinc-300",
    }
  );
}

export const CLASS_META: Record<string, { zh: string; color: string; bg: string }> = {
  MAGE: { zh: "法师", color: "#0ea5e9", bg: "bg-sky-500/15 text-sky-700 dark:text-sky-300 border-sky-500/30" },
  HUNTER: { zh: "猎人", color: "#22c55e", bg: "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30" },
  WARRIOR: { zh: "战士", color: "#ef4444", bg: "bg-red-500/15 text-red-700 dark:text-red-300 border-red-500/30" },
  DRUID: { zh: "德鲁伊", color: "#f97316", bg: "bg-orange-500/15 text-orange-700 dark:text-orange-300 border-orange-500/30" },
  PALADIN: { zh: "圣骑士", color: "#eab308", bg: "bg-yellow-500/15 text-yellow-700 dark:text-yellow-300 border-yellow-500/30" },
  PRIEST: { zh: "牧师", color: "#94a3b8", bg: "bg-zinc-500/15 text-zinc-700 dark:text-zinc-200 border-zinc-500/30" },
  ROGUE: { zh: "潜行者", color: "#84cc16", bg: "bg-lime-500/15 text-lime-700 dark:text-lime-300 border-lime-500/30" },
  SHAMAN: { zh: "萨满祭司", color: "#3b82f6", bg: "bg-blue-500/15 text-blue-700 dark:text-blue-300 border-blue-500/30" },
  WARLOCK: { zh: "术士", color: "#a855f7", bg: "bg-purple-500/15 text-purple-700 dark:text-purple-300 border-purple-500/30" },
  DEMONHUNTER: { zh: "恶魔猎手", color: "#14b8a6", bg: "bg-teal-500/15 text-teal-700 dark:text-teal-300 border-teal-500/30" },
  DEATHKNIGHT: { zh: "死亡骑士", color: "#06b6d4", bg: "bg-cyan-500/15 text-cyan-700 dark:text-cyan-300 border-cyan-500/30" },
  NEUTRAL: { zh: "中立", color: "#86868b", bg: "bg-zinc-500/15 text-zinc-700 dark:text-zinc-300 border-zinc-500/30" },
};

export function rarityAccent(rarity: string): string {
  switch (rarity?.toUpperCase()) {
    case "LEGENDARY":
      return "#f59e0b";
    case "EPIC":
      return "#a855f7";
    case "RARE":
      return "#3b82f6";
    case "COMMON":
      return "#cbd5e1";
    default:
      return "#64748b";
  }
}

export function cardTileUrl(cardId: string): string {
  return `https://art.hearthstonejson.com/v1/tiles/${cardId}.jpg`;
}

export function cardRenderUrl(
  cardId: string,
  locale = "zhCN",
  size: "256x" | "512x" = "256x"
): string {
  return `https://art.hearthstonejson.com/v1/render/latest/${locale}/${size}/${cardId}.png`;
}

export interface HearthPilotEnvCheckItem {
  id: string;
  label: string;
  ok: boolean;
  detail: string;
  hintCommand?: string | null;
}

export interface HearthPilotEnvCheck {
  ready: boolean;
  resolvedRoot?: string | null;
  resolvedPython?: string | null;
  resolvedDotnet?: string | null;
  resolvedCheckpoint?: string | null;
  cudaAvailable: boolean;
  items: HearthPilotEnvCheckItem[];
}

export interface HearthPilotProfileEntry {
  id: string;
  label: string;
  deckName: string;
  hasModel: boolean;
  isAuto: boolean;
}

export interface HearthPilotWinrate {
  text: string;
  winProb?: number | null;
  neuralWinProb?: number | null;
  tone: "muted" | "good" | "mid" | "bad" | string;
}

export interface HearthPilotCardChoice {
  cardId: string;
  name: string;
  cost: number;
}

export interface HearthPilotMulliganView {
  keep: HearthPilotCardChoice[];
  replace: HearthPilotCardChoice[];
}

export interface HearthPilotChooseOption {
  index: number;
  cardId: string;
  name: string;
  cost: number;
  scoreText: string;
  lethal: boolean;
  isBest: boolean;
}

export interface HearthPilotChooseView {
  sourceName: string;
  options: HearthPilotChooseOption[];
}

export interface HearthPilotFollowUp {
  index: number;
  text: string;
}

export interface HearthPilotCandidate {
  text: string;
  scoreText: string;
  isBest: boolean;
}

export interface HearthPilotAdviseView {
  metaLine?: string | null;
  rerankerChanged: boolean;
  nextStep?: string | null;
  followUps: HearthPilotFollowUp[];
  candidates: HearthPilotCandidate[];
  warnings: string[];
}

export interface HearthPilotState {
  running: boolean;
  modelReady: boolean;
  phase: "stopped" | "booting" | "ready" | "evaluating" | "error" | string;
  dotColor: "amber" | "emerald" | "rose" | string;
  title: string;
  activeProfile: string;
  activeProfileLabel: string;
  profiles: HearthPilotProfileEntry[];
  inGame: boolean;
  pausedReason?: string | null;
  posteriorText: string;
  winrate: HearthPilotWinrate;
  lethalBanner?: string | null;
  responseKind: "none" | "mulligan" | "choose" | "advise" | string;
  mulligan?: HearthPilotMulliganView | null;
  choose?: HearthPilotChooseView | null;
  advise?: HearthPilotAdviseView | null;
  footer: string;
  lastError?: string | null;
  updatedAt: number;
}
