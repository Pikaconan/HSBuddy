// Pure, unit-tested helpers for the BYOK AI advisor plugin.
// URL validation and prompt parsing here mirror the Rust backend so both ends
// reject the same invalid inputs and degrade gracefully on free-form model text.
import type { AppSettings } from "../types/tracker";

export interface AiAdvisorPreset {
  id: string;
  label: string;
  baseUrl: string;
  liveModel: string;
  reviewModel: string;
  hint: string;
}

export const AI_ADVISOR_PRESETS: AiAdvisorPreset[] = [
  {
    id: "deepseek",
    label: "DeepSeek",
    baseUrl: "https://api.deepseek.com/v1",
    liveModel: "deepseek-chat",
    reviewModel: "deepseek-reasoner",
    hint: "局内快速问答用 chat，战后深度复盘用 reasoner",
  },
  {
    id: "openai",
    label: "OpenAI",
    baseUrl: "https://api.openai.com/v1",
    liveModel: "gpt-4o-mini",
    reviewModel: "gpt-4o",
    hint: "gpt-4o-mini 响应快，gpt-4o 复盘更细致",
  },
  {
    id: "gemini",
    label: "Gemini (OpenAI 兼容)",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    liveModel: "gemini-2.5-flash",
    reviewModel: "gemini-2.5-pro",
    hint: "使用 Google AI Studio 的 API Key，走 OpenAI 兼容端点",
  },
  {
    id: "ollama",
    label: "本地 Ollama",
    baseUrl: "http://127.0.0.1:11434/v1",
    liveModel: "qwen2.5:14b",
    reviewModel: "",
    hint: "本地回环可留空 API Key；复盘模型留空时自动复用局内模型",
  },
];

/**
 * Fill Base URL + model names from a preset while NEVER touching apiKey
 * (or any other field the user already configured).
 */
export function applyAiAdvisorPreset(presetId: string): Partial<AppSettings> | null {
  const preset = AI_ADVISOR_PRESETS.find((p) => p.id === presetId);
  if (!preset) return null;
  return {
    aiAdvisorBaseUrl: preset.baseUrl,
    aiAdvisorLiveModel: preset.liveModel,
    aiAdvisorReviewModel: preset.reviewModel,
  };
}

export type UrlValidationResult =
  | { ok: true; normalized: string }
  | { ok: false; error: string };

export function isLoopbackBaseUrl(url: string): boolean {
  const rest = url.includes("://") ? url.slice(url.indexOf("://") + 3) : url;
  const authority = rest.split("/")[0] ?? "";
  let host: string;
  if (authority.startsWith("[")) {
    const end = authority.indexOf("]");
    host = end >= 0 ? authority.slice(0, end + 1) : authority;
  } else {
    const colon = authority.lastIndexOf(":");
    host = colon >= 0 ? authority.slice(0, colon) : authority;
  }
  const lower = host.toLowerCase();
  return lower === "127.0.0.1" || lower === "localhost";
}

function parseIPv4(host: string): number[] | null {
  const parts = host.split(".");
  if (parts.length !== 4) return null;
  const nums = parts.map((part) => (/^\d{1,3}$/.test(part) ? Number(part) : NaN));
  if (nums.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) return null;
  return nums;
}

function isPublicV4(octets: number[]): boolean {
  const [a, b, c] = octets;
  if (a === 0 || a === 10 || a === 127 || a >= 224) return false;
  if (a === 100 && b >= 64 && b <= 127) return false; // CGNAT 100.64.0.0/10
  if (a === 169 && b === 254) return false;
  if (a === 172 && b >= 16 && b <= 31) return false;
  if (a === 192 && b === 168) return false;
  if (a === 192 && b === 0 && (c === 0 || c === 2)) return false;
  if (a === 198 && (b === 18 || b === 19)) return false;
  if (a === 198 && b === 51 && c === 100) return false;
  if (a === 203 && b === 0 && c === 113) return false;
  if (a === 192 && b === 88 && c === 99) return false;
  return true;
}

function isPublicV6(inner: string): boolean {
  const lower = inner.toLowerCase();
  if (lower === "::" || lower === "::1") return false;
  const mappedDotted = lower.match(/^::ffff:(\d+\.\d+\.\d+\.\d+)$/);
  if (mappedDotted) {
    const v4 = parseIPv4(mappedDotted[1]);
    return v4 ? isPublicV4(v4) : false;
  }
  const compatDotted = lower.match(/^::(\d+\.\d+\.\d+\.\d+)$/);
  if (compatDotted) {
    const v4 = parseIPv4(compatDotted[1]);
    return v4 ? isPublicV4(v4) : false;
  }
  const mappedHex = lower.match(/^::ffff:([0-9a-f]{1,4}):([0-9a-f]{1,4})$/);
  if (mappedHex) {
    const hi = Number.parseInt(mappedHex[1], 16);
    const lo = Number.parseInt(mappedHex[2], 16);
    return isPublicV4([(hi >> 8) & 255, hi & 255, (lo >> 8) & 255, lo & 255]);
  }
  const first = lower.split(":")[0];
  if (first) {
    const n = Number.parseInt(first, 16);
    if (!Number.isNaN(n)) {
      if ((n & 0xfe00) === 0xfc00) return false; // fc00::/7 unique local
      if ((n & 0xffc0) === 0xfe80) return false; // fe80::/10 link local
      if ((n & 0xff00) === 0xff00) return false; // ff00::/8 multicast
    }
  }
  return true;
}

export function validateAiBaseUrl(raw: string): UrlValidationResult {
  if (/[\u0000-\u001f\u007f]/.test(raw)) {
    return { ok: false, error: "Base URL 不能包含空白或控制字符" };
  }
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false, error: "请填写模型服务 Base URL" };
  if (/\s/.test(trimmed)) {
    return { ok: false, error: "Base URL 不能包含空白或控制字符" };
  }
  if (trimmed.includes("?")) {
    return { ok: false, error: "Base URL 不能包含查询参数（?）" };
  }
  if (trimmed.includes("#")) {
    return { ok: false, error: "Base URL 不能包含片段（#）" };
  }
  const sep = trimmed.indexOf("://");
  if (sep < 0) {
    return { ok: false, error: "Base URL 必须以 https:// 或本地 http:// 开头" };
  }
  const scheme = trimmed.slice(0, sep).toLowerCase();
  if (scheme !== "https" && scheme !== "http") {
    return { ok: false, error: "Base URL 仅支持 https://（本地回环可用 http://）" };
  }
  const rest = trimmed.slice(sep + 3);
  if (!rest) return { ok: false, error: "Base URL 缺少主机名" };
  const slash = rest.indexOf("/");
  const authority = slash >= 0 ? rest.slice(0, slash) : rest;
  const path = slash >= 0 ? rest.slice(slash) : "";
  if (!authority) return { ok: false, error: "Base URL 缺少主机名" };
  if (authority.includes("@")) {
    return { ok: false, error: "Base URL 不允许包含用户凭据（user:pass@）" };
  }
  if (authority.includes("\\")) {
    return { ok: false, error: "Base URL 主机格式无效" };
  }
  let host: string;
  let port: string | null = null;
  if (authority.startsWith("[")) {
    const end = authority.indexOf("]");
    if (end < 0) return { ok: false, error: "Base URL 主机格式无效" };
    host = authority.slice(0, end + 1);
    const portPart = authority.slice(end + 1);
    if (portPart) {
      if (!portPart.startsWith(":")) {
        return { ok: false, error: "Base URL 端口格式无效" };
      }
      port = portPart.slice(1);
    }
  } else {
    const colon = authority.lastIndexOf(":");
    if (colon >= 0) {
      const h = authority.slice(0, colon);
      if (h.includes(":")) return { ok: false, error: "Base URL 主机格式无效" };
      host = h;
      port = authority.slice(colon + 1);
    } else {
      host = authority;
    }
  }
  if (!host) return { ok: false, error: "Base URL 缺少主机名" };
  if (port !== null) {
    if (!port || !/^\d+$/.test(port) || port.length > 5) {
      return { ok: false, error: "Base URL 端口格式无效" };
    }
    const pn = Number(port);
    if (pn === 0 || pn > 65535) {
      return { ok: false, error: "Base URL 端口超出范围" };
    }
  }
  if (!/^[A-Za-z0-9.\-[\]:]+$/.test(host)) {
    return { ok: false, error: "Base URL 主机名包含非法字符" };
  }
  const hostLower = host.toLowerCase();
  if (
    hostLower.includes("..") ||
    hostLower.startsWith(".") ||
    hostLower.endsWith(".") ||
    hostLower.startsWith("-")
  ) {
    return { ok: false, error: "Base URL 主机名无效" };
  }
  const isBracketV6 = hostLower.startsWith("[") && hostLower.endsWith("]");
  if (isBracketV6) {
    const inner = hostLower.slice(1, -1);
    if (!inner || !/^[0-9a-f:.]+$/.test(inner)) {
      return { ok: false, error: "Base URL 主机名无效" };
    }
    if (scheme === "http") {
      return { ok: false, error: "http:// 仅允许主机 127.0.0.1 或 localhost" };
    }
    if (!isPublicV6(inner)) {
      return { ok: false, error: "Base URL 不允许指向私网、回环、链路本地或未指定地址" };
    }
  } else if (/^[0-9.]+$/.test(hostLower)) {
    const v4 = parseIPv4(hostLower);
    if (!v4) return { ok: false, error: "Base URL 主机名无效" };
    if (scheme === "http") {
      if (hostLower !== "127.0.0.1") {
        return { ok: false, error: "http:// 仅允许主机 127.0.0.1 或 localhost" };
      }
    } else if (!isPublicV4(v4)) {
      return { ok: false, error: "Base URL 不允许指向私网、回环、链路本地或保留地址" };
    }
  } else if (scheme === "http") {
    if (hostLower !== "localhost") {
      return { ok: false, error: "http:// 仅允许主机 127.0.0.1 或 localhost" };
    }
  } else if (hostLower === "localhost") {
    return { ok: false, error: "https:// 不允许指向 localhost，请使用公网域名或允许的 https 服务" };
  }
  if (path.includes("..")) {
    return { ok: false, error: "Base URL 路径不允许包含路径穿越（..）" };
  }
  const pathLower = path.toLowerCase();
  if (pathLower.includes("%2e") || pathLower.includes("%2f") || pathLower.includes("%5c")) {
    return { ok: false, error: "Base URL 路径不允许包含编码后的路径穿越或反斜杠" };
  }
  if (path.includes("\\")) {
    return { ok: false, error: "Base URL 路径包含非法字符" };
  }
  if (path.split("/").some((seg) => seg === "." || seg === "..")) {
    return { ok: false, error: "Base URL 路径不允许包含 . 或 .. 段" };
  }
  if (/[\s\u0000-\u001f\u007f]/.test(path)) {
    return { ok: false, error: "Base URL 路径包含空白或控制字符" };
  }
  let normalizedPath = path.replace(/\/+$/, "");
  if (normalizedPath === "/") normalizedPath = "";
  if (normalizedPath && !normalizedPath.startsWith("/")) {
    return { ok: false, error: "Base URL 路径格式无效" };
  }
  const authorityNorm = port !== null ? `${hostLower}:${port}` : hostLower;
  const candidate = `${scheme}://${authorityNorm}${normalizedPath}`;
  // Re-parse with the standard WHATWG URL parser so obfuscated IPv4 forms
  // (0x7f000001, 2130706433, 127.1, 0177.0.0.1) cannot bypass the private/
  // loopback checks by normalizing to 127.0.0.1.
  let parsed: URL;
  try {
    parsed = new URL(candidate);
  } catch {
    return { ok: false, error: "Base URL 格式无效" };
  }
  if (parsed.username || parsed.password || parsed.search || parsed.hash) {
    return { ok: false, error: "Base URL 不允许包含凭据、查询参数或片段" };
  }
  const canonicalHost = parsed.hostname.toLowerCase();
  const isCanonicalBracketV6 = canonicalHost.startsWith("[") && canonicalHost.endsWith("]");
  const bareHost = isCanonicalBracketV6 ? canonicalHost.slice(1, -1) : canonicalHost;
  if (isCanonicalBracketV6) {
    if (scheme === "http") {
      return { ok: false, error: "http:// 仅允许主机 127.0.0.1 或 localhost" };
    }
    if (!isPublicV6(bareHost)) {
      return { ok: false, error: "Base URL 不允许指向私网、回环、链路本地或未指定地址" };
    }
  } else if (/^\d{1,3}(\.\d{1,3}){3}$/.test(bareHost)) {
    const canonV4 = parseIPv4(bareHost);
    if (!canonV4) return { ok: false, error: "Base URL 主机名无效" };
    if (scheme === "http") {
      if (bareHost !== "127.0.0.1" || hostLower !== "127.0.0.1") {
        return { ok: false, error: "http:// 仅允许主机 127.0.0.1 或 localhost" };
      }
    } else if (!isPublicV4(canonV4)) {
      return { ok: false, error: "Base URL 不允许指向私网、回环、链路本地或保留地址" };
    }
  } else if (scheme === "http") {
    if (bareHost !== "localhost" || hostLower !== "localhost") {
      return { ok: false, error: "http:// 仅允许主机 127.0.0.1 或 localhost" };
    }
  } else {
    const domain = bareHost.replace(/\.$/, "");
    if (
      domain === "localhost" ||
      domain.endsWith(".localhost") ||
      domain.endsWith(".local") ||
      domain.endsWith(".internal") ||
      domain.endsWith(".home.arpa") ||
      !domain.includes(".")
    ) {
      return { ok: false, error: "Base URL 不允许指向本地或非公网域名" };
    }
  }
  return { ok: true, normalized: candidate };
}

export interface AiAdvisorConfigCheck {
  ready: boolean;
  reason?: string;
}

export function checkAiAdvisorConfig(
  settings: Partial<AppSettings> | null | undefined,
  mode: "live" | "review" = "live"
): AiAdvisorConfigCheck {
  const rawUrl = (settings?.aiAdvisorBaseUrl ?? "").trim();
  if (!rawUrl) {
    return { ready: false, reason: "请先填写模型服务 Base URL" };
  }
  const urlRes = validateAiBaseUrl(rawUrl);
  if (!urlRes.ok) {
    return { ready: false, reason: urlRes.error };
  }
  const apiKey = (settings?.aiAdvisorApiKey ?? "").trim();
  if (!isLoopbackBaseUrl(urlRes.normalized) && !apiKey) {
    return { ready: false, reason: "请先填写 API Key（本地 Ollama 可留空）" };
  }
  const liveModel = (settings?.aiAdvisorLiveModel ?? "").trim();
  const reviewModel = (settings?.aiAdvisorReviewModel ?? "").trim();
  if (mode === "live" && !liveModel) {
    return { ready: false, reason: "请先填写局内快速模型名称" };
  }
  if (mode === "review" && !reviewModel && !liveModel) {
    return { ready: false, reason: "请先填写复盘模型或局内模型名称" };
  }
  return { ready: true };
}

export interface ParsedAdvisorContent {
  structured: boolean;
  core: string;
  steps: string[];
  cautions: string[];
  raw: string;
}

function stringFromJson(value: unknown): string {
  if (typeof value === "string") return value.trim();
  if (Array.isArray(value)) {
    return value
      .map((v) => (typeof v === "string" ? v.trim() : ""))
      .filter(Boolean)
      .join("；");
  }
  if (typeof value === "number") return String(value);
  return "";
}

function listFromJson(value: unknown): string[] {
  if (Array.isArray(value)) {
    return value
      .map((item) => {
        if (typeof item === "string") return item.replace(/^[-•*]\s*/, "").trim();
        if (item && typeof item === "object") {
          const obj = item as Record<string, unknown>;
          return String(obj.text ?? obj.step ?? obj.content ?? "").trim();
        }
        return "";
      })
      .filter(Boolean);
  }
  if (typeof value === "string") {
    return value
      .split(/\r?\n/)
      .map((l) => l.replace(/^\s*(?:[-•*]|\d+[.、)])\s*/, "").trim())
      .filter(Boolean);
  }
  return [];
}

function tryParseJsonSections(raw: string): ParsedAdvisorContent | null {
  const trimmed = raw.trim();
  let candidate = trimmed;
  if (trimmed.startsWith("```")) {
    const afterFence = trimmed.replace(/^```(?:json|JSON)?\s*/, "");
    const end = afterFence.lastIndexOf("```");
    candidate = (end >= 0 ? afterFence.slice(0, end) : afterFence).trim();
  }
  if (!candidate.startsWith("{")) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(candidate);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;
  const obj = parsed as Record<string, unknown>;
  const core = stringFromJson(
    obj.core_advice ?? obj.coreAdvice ?? obj.core ?? obj["核心建议"] ?? ""
  );
  const steps = listFromJson(
    obj.steps ?? obj.recommended_steps ?? obj.recommendedSteps ?? obj["推荐步骤"] ?? []
  );
  const cautions = listFromJson(
    obj.cautions ?? obj.notes ?? obj.warnings ?? obj["注意事项"] ?? []
  );
  if (!core && steps.length === 0 && cautions.length === 0) return null;
  return { structured: true, core, steps, cautions, raw: trimmed };
}

type SectionKey = "core" | "steps" | "cautions";

function sectionKeyOfLine(line: string): SectionKey | null {
  const trimmed = line.trim();
  if (!trimmed) return null;
  let match = trimmed.match(/^#{1,4}\s*(.+?)\s*$/);
  if (!match) match = trimmed.match(/^\*\*(.+?)\*\*\s*[:：]?\s*$/);
  if (!match) match = trimmed.match(/^【(.+?)】\s*[:：]?\s*$/);
  if (!match) return null;
  const label = match[1].replace(/[：:]\s*$/, "").trim();
  return normalizeSectionLabel(label);
}

function normalizeSectionLabel(label: string): SectionKey | null {
  const clean = label.replace(/[：:\s]/g, "");
  if (clean.includes("核心建议") || clean.includes("核心结论") || clean === "核心") {
    return "core";
  }
  if (clean.includes("推荐步骤") || clean.includes("操作步骤") || clean === "步骤") {
    return "steps";
  }
  if (
    clean.includes("注意事项") ||
    clean.includes("风险提醒") ||
    clean.includes("防解")
  ) {
    return "cautions";
  }
  return null;
}

function stripListMarker(line: string): string {
  return line
    .replace(/^\s*(?:[-•*]|\d+[.、)])\s*/, "")
    .trim();
}

/**
 * Parse structured advice sections from model Markdown/JSON output.
 * Falls back to raw plain text when the model ignores the requested format.
 */
export function parseAdvisorContent(raw: string): ParsedAdvisorContent {
  const trimmed = (raw ?? "").trim();
  if (!trimmed) {
    return { structured: false, core: "", steps: [], cautions: [], raw: "" };
  }
  const jsonResult = tryParseJsonSections(trimmed);
  if (jsonResult) return jsonResult;

  let current: SectionKey | null = null;
  const coreLines: string[] = [];
  const stepLines: string[] = [];
  const cautionLines: string[] = [];
  let foundSection = false;

  for (const line of trimmed.split(/\r?\n/)) {
    const trimmedLine = line.trim();
    // Handle inline "核心建议：xxx" style headings.
    const inlineMatch = trimmedLine.match(
      /^(?:\*\*)?(核心建议|核心结论|推荐步骤|操作步骤|注意事项|风险提醒)(?:\*\*)?\s*[:：]\s*(.*)$/
    );
    if (inlineMatch) {
      const key = normalizeSectionLabel(inlineMatch[1]);
      if (key) {
        current = key;
        foundSection = true;
        const rest = inlineMatch[2].trim();
        if (rest) {
          if (key === "core") coreLines.push(rest);
          else if (key === "steps") stepLines.push(rest);
          else cautionLines.push(rest);
        }
        continue;
      }
    }
    const heading = sectionKeyOfLine(trimmedLine);
    if (heading) {
      current = heading;
      foundSection = true;
      continue;
    }
    if (!current) {
      // Lines before the first heading are ignored for structured parsing.
      continue;
    }
    if (!trimmedLine) continue;
    if (current === "core") coreLines.push(stripListMarker(trimmedLine));
    else if (current === "steps") {
      const cleaned = stripListMarker(trimmedLine);
      if (cleaned) stepLines.push(cleaned);
    } else {
      const cleaned = stripListMarker(trimmedLine);
      if (cleaned) cautionLines.push(cleaned);
    }
  }

  if (!foundSection) {
    return { structured: false, core: "", steps: [], cautions: [], raw: trimmed };
  }
  return {
    structured: true,
    core: coreLines.join(" ").trim(),
    steps: stepLines.filter(Boolean),
    cautions: cautionLines.filter(Boolean),
    raw: trimmed,
  };
}

export type ReviewBlock =
  | { type: "heading"; level: number; text: string }
  | { type: "paragraph"; text: string }
  | { type: "list"; items: string[] }
  | { type: "ordered"; items: string[] };

export function parseReviewBlocks(markdown: string): ReviewBlock[] {
  const lines = (markdown ?? "").split(/\r?\n/);
  const blocks: ReviewBlock[] = [];
  let paragraph: string[] = [];
  let list: string[] = [];
  let ordered: string[] = [];
  let listMode: "unordered" | "ordered" | null = null;

  const flushParagraph = () => {
    if (paragraph.length) {
      blocks.push({ type: "paragraph", text: paragraph.join(" ").trim() });
      paragraph = [];
    }
  };
  const flushList = () => {
    if (listMode === "unordered" && list.length) {
      blocks.push({ type: "list", items: list });
    } else if (listMode === "ordered" && ordered.length) {
      blocks.push({ type: "ordered", items: ordered });
    }
    list = [];
    ordered = [];
    listMode = null;
  };

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line) {
      flushParagraph();
      flushList();
      continue;
    }
    const headingMatch = line.match(/^(#{1,6})\s+(.*)$/);
    if (headingMatch) {
      flushParagraph();
      flushList();
      blocks.push({
        type: "heading",
        level: headingMatch[1].length,
        text: headingMatch[2].trim(),
      });
      continue;
    }
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(line)) {
      flushParagraph();
      flushList();
      continue;
    }
    const orderedMatch = line.match(/^(\d+)[.、)]\s+(.*)$/);
    if (orderedMatch) {
      flushParagraph();
      if (listMode !== "ordered") flushList();
      listMode = "ordered";
      ordered.push(orderedMatch[2].trim());
      continue;
    }
    const unorderedMatch = line.match(/^[-*•]\s+(.*)$/);
    if (unorderedMatch) {
      flushParagraph();
      if (listMode !== "unordered") flushList();
      listMode = "unordered";
      list.push(unorderedMatch[1].trim());
      continue;
    }
    if (listMode) flushList();
    paragraph.push(line);
  }
  flushParagraph();
  flushList();
  return blocks;
}

export interface InlineSegment {
  bold: boolean;
  text: string;
}

export function splitInlineBold(text: string): InlineSegment[] {
  const segments: InlineSegment[] = [];
  const regex = /\*\*(.+?)\*\*/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      segments.push({ bold: false, text: text.slice(lastIndex, match.index) });
    }
    segments.push({ bold: true, text: match[1] });
    lastIndex = match.index + match[0].length;
  }
  if (lastIndex < text.length) {
    segments.push({ bold: false, text: text.slice(lastIndex) });
  }
  if (segments.length === 0) segments.push({ bold: false, text });
  return segments;
}

export interface AdvisorTurnInfo {
  turn?: number;
  phase?: string;
}

export function isAdvisorAnswerStale(
  answer: AdvisorTurnInfo | null | undefined,
  current: AdvisorTurnInfo
): boolean {
  if (!answer) return false;
  if (typeof answer.turn === "number" && answer.turn > 0) {
    if ((current.turn ?? 0) > answer.turn) return true;
  }
  if (answer.phase && current.phase && answer.phase !== current.phase) {
    return answer.phase === "PLAYING" || current.phase === "PLAYING"
      ? answer.phase !== current.phase
      : false;
  }
  return false;
}

export function formatAdvisorFooter(params: {
  model?: string | null;
  latencyMs?: number;
  promptTokens?: number | null;
  completionTokens?: number | null;
}): string {
  const parts: string[] = [];
  if (params.model) parts.push(params.model);
  if (typeof params.latencyMs === "number" && params.latencyMs > 0) {
    parts.push(`${(params.latencyMs / 1000).toFixed(1)}s`);
  }
  const p = params.promptTokens ?? 0;
  const c = params.completionTokens ?? 0;
  if (p > 0 || c > 0) {
    parts.push(`${p + c} tokens`);
  }
  return parts.join(" · ");
}
