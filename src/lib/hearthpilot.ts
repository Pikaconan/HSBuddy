// HearthPilot only supports Standard constructed matches. Keep the decision
// pure so the overlay panel and tests share one source of truth.
export function isHearthPilotMatchSupported(gameFormat?: string | null): boolean {
  return (gameFormat ?? "").trim().toUpperCase() === "STANDARD";
}

export function isHearthPilotManualActionEnabled(params: {
  locked: boolean;
  gameFormat?: string | null;
  pausedReason?: string | null;
  busy?: boolean;
}): boolean {
  if (!params.locked) return false; // unlocked = layout preview, no actions
  if (params.busy) return false;
  if (params.pausedReason) return false;
  return isHearthPilotMatchSupported(params.gameFormat);
}

// Backend footer signals for offline replay lifecycle. The PluginsPage notice
// must be reconciled against these so a cancelled/queued replay never leaves a
// stale "will show after warmup" message hanging in the UI.
export function isHearthPilotReplayCancelledFooter(footer?: string | null): boolean {
  const text = (footer ?? "").trim();
  if (!text) return false;
  return /(取消|作废).*离线回放|暂不执行离线回放/.test(text);
}

export function isHearthPilotReplayCompleted(params: {
  responseKind?: string | null;
  footer?: string | null;
  inGame?: boolean;
}): boolean {
  return (
    !params.inGame &&
    params.responseKind === "advise" &&
    (params.footer ?? "").includes("评估完成")
  );
}

// Terminal replay failures that only update the footer (no lastError field),
// e.g. a log without any local main turn to analyze.
export function isHearthPilotReplayFailedFooter(footer?: string | null): boolean {
  const text = (footer ?? "").trim();
  if (!text) return false;
  return (
    text.includes("未找到指定的 Power.log 文件") ||
    text.includes("无法回放日志") ||
    text.includes("离线回放评估失败") ||
    text.includes("日志中未解析到我方回合") ||
    text.includes("评估失败")
  );
}

// Resolve a human-readable failure message for the submitted replay notice.
// Structural phase === "error" is authoritative even when lastError is empty
// and the footer is not one of the known Chinese phrases.
export function resolveHearthPilotReplayFailure(params: {
  phase?: string | null;
  footer?: string | null;
  lastError?: string | null;
}): string | null {
  const footer = (params.footer ?? "").trim();
  const lastError = (params.lastError ?? "").trim();
  if (isHearthPilotReplayCancelledFooter(footer)) {
    return footer;
  }
  if (isHearthPilotReplayFailedFooter(footer)) {
    return footer;
  }
  if ((params.phase ?? "").trim().toLowerCase() === "error") {
    return lastError || footer || "离线回放评估失败";
  }
  return null;
}
