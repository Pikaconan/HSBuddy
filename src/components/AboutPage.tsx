import React, { useCallback, useEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import {
  Check,
  Copy,
  Database,
  ExternalLink,
  FileSearch,
  FolderOpen,
  Globe,
  Lock,
  Plug,
  ShieldCheck,
  Sparkles,
  Users,
  X,
  Zap,
} from "lucide-react";
import { api } from "../lib/tauri";
import type { CardDbStatus, LogConfigStatus } from "../types/tracker";
import { BrandLogo } from "./BrandLogo";

declare const __APP_VERSION__: string;

interface AboutPageProps {
  logConfig: LogConfigStatus | null;
  cardDb: CardDbStatus | null;
}

const FALLBACK_VERSION = typeof __APP_VERSION__ === "string" ? __APP_VERSION__ : "";

const REPO_URL = "https://github.com/Pikaconan/HearthLens";
const ISSUES_URL = "https://github.com/Pikaconan/HearthLens/issues";
const RELEASES_URL = "https://github.com/Pikaconan/HearthLens/releases";

const PRINCIPLES = [
  {
    icon: ShieldCheck,
    title: "100% 纯官方日志",
    desc: "仅解析《炉石传说》官方日志输出（Power.log / Decks.log / LoadingScreen.log），绝不读取游戏内存、不注入进程、不修改客户端文件。",
  },
  {
    icon: Lock,
    title: "本地离线隐私优先",
    desc: "卡组、战绩、录像与设置均存储在本地数据目录，无账号登录、无隐私数据上报，绿色单文件不写注册表。",
  },
  {
    icon: Zap,
    title: "轻量化低开销",
    desc: "Rust 原生后端结合 GPU 零拷贝硬编录屏与按需加载，尽量把系统资源留给游戏。",
  },
];

const CREDITS = [
  {
    icon: Database,
    name: "HearthstoneJSON",
    url: "https://hearthstonejson.com/",
    desc: "全量卡牌数据与多语言元数据",
  },
  {
    icon: Globe,
    name: "HSGuru",
    url: "https://www.hsguru.com/",
    desc: "环境卡组与起手留牌数据来源",
  },
  {
    icon: Plug,
    name: "HearthPilot",
    url: "https://github.com/AmazingAmbudance/HearthPilot",
    desc: "可选扩展 AI 决策辅助插件（AGPL-3.0 独立外部项目，按需本地部署）",
  },
];

function detectPlatform(): string {
  const ua = typeof navigator !== "undefined" ? navigator.userAgent || "" : "";
  if (/Windows/i.test(ua)) return "Windows";
  if (/Mac OS X|Macintosh/i.test(ua)) return "macOS";
  if (/Linux/i.test(ua)) return "Linux";
  return "未知平台";
}

export const AboutPage: React.FC<AboutPageProps> = ({ logConfig, cardDb }) => {
  const [version, setVersion] = useState<string>(FALLBACK_VERSION);
  const [copied, setCopied] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ kind: "ok" | "err"; text: string } | null>(null);
  const copyTimer = useRef<number | null>(null);

  useEffect(() => {
    let active = true;
    getVersion()
      .then((v) => {
        if (active && typeof v === "string" && v.trim()) {
          setVersion(v.trim());
        }
      })
      .catch(() => {
        // Non-Tauri preview falls back to the Vite-injected package.json version.
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(
    () => () => {
      if (copyTimer.current !== null) {
        window.clearTimeout(copyTimer.current);
      }
    },
    []
  );

  const copyText = useCallback(async (text: string, key: string) => {
    try {
      await api.copyToClipboard(text);
      setCopied(key);
      setNotice(null);
      if (copyTimer.current !== null) {
        window.clearTimeout(copyTimer.current);
      }
      copyTimer.current = window.setTimeout(() => {
        setCopied((cur) => (cur === key ? null : cur));
      }, 1600);
    } catch (err) {
      setNotice({ kind: "err", text: `复制失败：${String(err)}` });
    }
  }, []);

  const openExternal = useCallback(async (url: string) => {
    try {
      await api.openExternalUrl(url);
      setNotice(null);
    } catch (err) {
      setNotice({ kind: "err", text: `无法打开链接：${String(err)}` });
    }
  }, []);

  const openLogs = useCallback(async () => {
    try {
      await api.openLogsFolder();
      setNotice(null);
    } catch (err) {
      setNotice({ kind: "err", text: `打开日志目录失败：${String(err)}` });
    }
  }, []);

  const versionLabel = version ? `v${version}` : "v—";
  const cardDbSummary = cardDb
    ? `${cardDb.cardCount} 张 (${cardDb.locale})`
    : "未加载";
  const logSummary = logConfig?.configured ? "已就绪" : "待配置";
  const diagnosticSummary = `HearthLens ${versionLabel} | 卡牌库: ${cardDbSummary} | 日志配置: ${logSummary} | 平台: ${detectPlatform()}`;

  return (
    <div className="mx-auto max-w-4xl space-y-6 pb-8">
      <div className="flex items-end justify-between border-b border-[var(--border)] pb-3">
        <div>
          <h1 className="text-lg font-bold tracking-tight text-[var(--text-primary)]">关于炉境</h1>
          <p className="mt-0.5 text-xs text-[var(--text-secondary)]">
            HearthLens（炉镜）版本信息、隐私承诺与开源致谢
          </p>
        </div>
      </div>

      {notice && (
        <div
          role="alert"
          className={`fixed right-5 top-5 z-50 flex max-w-sm items-start justify-between gap-3 rounded-xl border px-4 py-3 text-xs shadow-lg backdrop-blur-md ${
            notice.kind === "err"
              ? "border-rose-500/35 bg-rose-500/15 text-rose-700 dark:bg-rose-950/85 dark:text-rose-100"
              : "border-[var(--accent-border)] bg-[var(--bg-elevated)]/95 text-[var(--accent-text)]"
          }`}
        >
          <span className="break-all leading-relaxed">{notice.text}</span>
          <button
            type="button"
            onClick={() => setNotice(null)}
            className="shrink-0 rounded p-0.5 hover:bg-[var(--bg-hover)]"
            aria-label="关闭提示"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      {/* 1. Brand Hero */}
      <section className="apple-card rounded-2xl p-6 space-y-5">
        <div className="flex flex-col gap-4 sm:flex-row sm:items-start">
          <BrandLogo />
          <div className="min-w-0 flex-1 space-y-2">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-xl font-bold tracking-tight text-[var(--text-primary)]">
                HearthLens（炉镜）
              </h2>
              <span className="apple-subtle rounded-full px-2.5 py-0.5 font-mono text-[11px] font-medium text-[var(--text-secondary)]">
                {versionLabel}
              </span>
            </div>
            <p className="text-xs leading-relaxed text-[var(--text-secondary)]">
              轻量化《炉石传说》纯日志桌面记牌器
            </p>
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-[var(--text-tertiary)]">
              <span>Tauri v2</span>
              <span>·</span>
              <span>Rust</span>
              <span>·</span>
              <span>React 19</span>
              <span>·</span>
              <span>本地离线优先</span>
            </div>
          </div>
        </div>

        <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
          {[
            { label: "GitHub 仓库", url: REPO_URL, primary: true },
            { label: "问题反馈", url: ISSUES_URL, primary: false },
            { label: "版本发布", url: RELEASES_URL, primary: false },
          ].map((link) => (
            <button
              key={link.url}
              type="button"
              onClick={() => void openExternal(link.url)}
              className={`${
                link.primary ? "apple-btn-primary" : "apple-btn-secondary"
              } inline-flex items-center justify-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium`}
            >
              <ExternalLink className="h-3.5 w-3.5" />
              {link.label}
            </button>
          ))}
        </div>
      </section>

      {/* 2. Principles & Privacy */}
      <section className="space-y-3">
        <div className="flex items-center gap-2 px-1">
          <ShieldCheck className="h-4 w-4 text-[var(--accent)]" />
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">核心理念与安全承诺</h2>
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          {PRINCIPLES.map((item) => {
            const Icon = item.icon;
            return (
              <div key={item.title} className="apple-card flex flex-col rounded-2xl p-5 space-y-2.5">
                <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-[var(--accent-soft)] text-[var(--accent)]">
                  <Icon className="h-4 w-4" />
                </div>
                <div className="text-sm font-semibold text-[var(--text-primary)]">{item.title}</div>
                <p className="text-[11px] leading-relaxed text-[var(--text-secondary)]">{item.desc}</p>
              </div>
            );
          })}
        </div>
      </section>

      {/* 3. Community & Feedback */}
      <section className="apple-card rounded-2xl overflow-hidden">
        <div className="flex items-center gap-2.5 border-b border-[var(--border)] px-5 py-4">
          <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-[var(--accent-soft)] text-[var(--accent)]">
            <Users className="h-4 w-4" />
          </div>
          <div>
            <div className="text-sm font-semibold text-[var(--text-primary)]">交流与反馈</div>
            <div className="text-[11px] text-[var(--text-secondary)]">
              欢迎反馈使用问题、日志样本与新机制建议
            </div>
          </div>
        </div>

        <div className="p-5 space-y-4">
          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
            <div className="apple-subtle rounded-xl px-4 py-3.5 flex items-center justify-between gap-3">
              <div className="min-w-0">
                <div className="text-[11px] text-[var(--text-secondary)]">QQ 交流群</div>
                <div className="font-mono text-sm font-semibold text-[var(--text-primary)]">
                  1128868170
                </div>
              </div>
              <button
                type="button"
                onClick={() => void copyText("1128868170", "qq")}
                className="apple-btn-secondary inline-flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] font-medium"
              >
                {copied === "qq" ? (
                  <>
                    <Check className="h-3.5 w-3.5 text-emerald-500" /> 已复制
                  </>
                ) : (
                  <>
                    <Copy className="h-3.5 w-3.5" /> 复制
                  </>
                )}
              </button>
            </div>

            <div className="apple-subtle rounded-xl px-4 py-3.5 flex items-center justify-between gap-3">
              <div className="min-w-0">
                <div className="text-[11px] text-[var(--text-secondary)]">电子邮箱</div>
                <div className="font-mono text-sm font-semibold text-[var(--text-primary)]">
                  pikaconan@qq.com
                </div>
              </div>
              <button
                type="button"
                onClick={() => void copyText("pikaconan@qq.com", "email")}
                className="apple-btn-secondary inline-flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] font-medium"
              >
                {copied === "email" ? (
                  <>
                    <Check className="h-3.5 w-3.5 text-emerald-500" /> 已复制
                  </>
                ) : (
                  <>
                    <Copy className="h-3.5 w-3.5" /> 复制
                  </>
                )}
              </button>
            </div>
          </div>

          <div className="apple-subtle rounded-xl p-4 space-y-3">
            <div className="flex items-center gap-2">
              <FileSearch className="h-4 w-4 text-[var(--accent)]" />
              <div className="text-xs font-semibold text-[var(--text-primary)]">快速诊断辅助</div>
            </div>
            <div className="rounded-lg border border-[var(--border)] bg-[var(--bg-elevated)] px-3 py-2 font-mono text-[11px] leading-relaxed text-[var(--text-secondary)] break-all">
              {diagnosticSummary}
            </div>
            <div className="flex flex-wrap items-center gap-2.5">
              <button
                type="button"
                onClick={() => void openLogs()}
                className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium"
              >
                <FolderOpen className="h-3.5 w-3.5" />
                打开运行日志目录
              </button>
              <button
                type="button"
                onClick={() => void copyText(diagnosticSummary, "diag")}
                className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium"
              >
                {copied === "diag" ? (
                  <>
                    <Check className="h-3.5 w-3.5 text-emerald-500" /> 已复制
                  </>
                ) : (
                  <>
                    <Copy className="h-3.5 w-3.5" /> 复制诊断摘要
                  </>
                )}
              </button>
            </div>
            <p className="text-[11px] leading-relaxed text-[var(--text-tertiary)]">
              诊断摘要仅包含版本、卡牌库数量与语言、日志配置状态及操作系统平台，不包含用户名、本机路径、战网昵称或邮箱。
            </p>
          </div>
        </div>
      </section>

      {/* 4. Open Source Credits */}
      <section className="apple-card rounded-2xl overflow-hidden">
        <div className="flex items-center gap-2.5 border-b border-[var(--border)] px-5 py-4">
          <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-[var(--accent-soft)] text-[var(--accent)]">
            <Sparkles className="h-4 w-4" />
          </div>
          <div>
            <div className="text-sm font-semibold text-[var(--text-primary)]">开源致谢与数据来源</div>
            <div className="text-[11px] text-[var(--text-secondary)]">
              感谢开源社区与公开数据源的支持
            </div>
          </div>
        </div>

        <div className="p-5 space-y-3">
          <div className="space-y-2">
            {CREDITS.map((credit) => {
              const Icon = credit.icon;
              return (
                <div
                  key={credit.name}
                  className="apple-subtle flex items-center justify-between gap-3 rounded-xl px-4 py-3"
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-[var(--bg-elevated)] text-[var(--accent)] border border-[var(--border)]">
                      <Icon className="h-4 w-4" />
                    </div>
                    <div className="min-w-0">
                      <div className="text-xs font-semibold text-[var(--text-primary)]">
                        {credit.name}
                      </div>
                      <div className="text-[11px] leading-relaxed text-[var(--text-secondary)]">
                        {credit.desc}
                      </div>
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => void openExternal(credit.url)}
                    className="apple-btn-secondary inline-flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] font-medium"
                  >
                    访问
                    <ExternalLink className="h-3 w-3" />
                  </button>
                </div>
              );
            })}
          </div>
          <div className="pt-1 text-center text-[11px] text-[var(--text-tertiary)]">
            开源技术栈：Tauri · Rust · React 19 · Tailwind CSS · Lucide Icons
          </div>
        </div>
      </section>

      {/* 5. Copyright & Disclaimer */}
      <section className="rounded-2xl border border-[var(--border)] bg-[var(--bg-subtle)] px-5 py-4 text-center space-y-1">
        <p className="text-[11px] leading-relaxed text-[var(--text-secondary)]">
          《炉石传说》及相关卡牌美术与商标版权归 Blizzard Entertainment 所有；HearthLens（炉镜）为独立开源辅助工具，与暴雪娱乐无官方关联。
        </p>
      </section>
    </div>
  );
};
