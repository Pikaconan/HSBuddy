(function () {
  try {
    if (window !== window.top) return;
  } catch (_) {
    return;
  }

  const host = (location.hostname || "").toLowerCase();
  const isBlizzard = host === "hs.blizzard.cn" || host.endsWith(".blizzard.cn");
  const isYingdi = host === "iyingdi.com" || host.endsWith(".iyingdi.com");
  const isDashen = host === "ds.163.com" || host.endsWith(".ds.163.com");
  if (!isBlizzard && !isYingdi && !isDashen) return;

  if (window.__HSBUDDY_NEWS_LOADED__) return;
  window.__HSBUDDY_NEWS_LOADED__ = true;

  function utf8ToBase64Url(str) {
    const bytes = new TextEncoder().encode(str);
    let bin = "";
    for (let i = 0; i < bytes.length; i++) {
      bin += String.fromCharCode(bytes[i]);
    }
    return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  }

  // Serialized bridge queue so rapid `hsbuddy-news://` messages never cancel each other on WebView2
  const bridgeQueue = [];
  let bridgeDraining = false;

  function drainBridgeQueue() {
    if (bridgeDraining || bridgeQueue.length === 0) return;
    bridgeDraining = true;
    const nextUrl = bridgeQueue.shift();
    try {
      window.location.href = nextUrl;
    } catch (_) {}
    setTimeout(function () {
      bridgeDraining = false;
      drainBridgeQueue();
    }, 65);
  }

  function sendBridge(action, params) {
    try {
      const qs = Object.keys(params || {})
        .map((k) => encodeURIComponent(k) + "=" + encodeURIComponent(String(params[k])))
        .join("&");
      const url = "hsbuddy-news://" + action + (qs ? "?" + qs : "");
      bridgeQueue.push(url);
      drainBridgeQueue();
    } catch (_) {}
  }

  function isInAppHost(h) {
    const lh = (h || "").toLowerCase();
    return (
      lh === "hs.blizzard.cn" ||
      lh.endsWith(".blizzard.cn") ||
      lh === "iyingdi.com" ||
      lh.endsWith(".iyingdi.com") ||
      lh === "ds.163.com" ||
      lh.endsWith(".ds.163.com")
    );
  }

  function resolveUrl(href) {
    if (!href) return null;
    try {
      return new URL(href, location.href);
    } catch (_) {
      return null;
    }
  }

  function cleanText(s, maxLen) {
    const t = String(s || "")
      .replace(/<[^>]+>/g, " ")
      .replace(/\s+/g, " ")
      .trim();
    if (!maxLen || t.length <= maxLen) return t;
    return t.slice(0, maxLen - 1) + "…";
  }

  // ==================== 1. Intercept target="_blank" & window.open ====================
  try {
    const origOpen = window.open;
    window.open = function (url, target, features) {
      const resolved = resolveUrl(url);
      if (resolved && (resolved.protocol === "http:" || resolved.protocol === "https:")) {
        if (isInAppHost(resolved.hostname)) {
          window.location.href = resolved.toString();
          return window;
        }
        sendBridge("open-external", { u: resolved.toString() });
        return null;
      }
      return origOpen ? origOpen.call(window, url, target, features) : null;
    };
  } catch (_) {}

  document.addEventListener(
    "click",
    function (e) {
      try {
        const a = e.target && e.target.closest ? e.target.closest("a[href]") : null;
        if (!a) return;
        const href = a.getAttribute("href");
        if (!href || href.startsWith("#") || href.startsWith("javascript:")) return;
        const resolved = resolveUrl(href);
        if (!resolved || (resolved.protocol !== "http:" && resolved.protocol !== "https:")) return;
        const target = (a.getAttribute("target") || "").toLowerCase();
        if (!isInAppHost(resolved.hostname)) {
          e.preventDefault();
          e.stopPropagation();
          sendBridge("open-external", { u: resolved.toString() });
          return;
        }
        if (target === "_blank") {
          e.preventDefault();
          window.location.href = resolved.toString();
        }
      } catch (_) {}
    },
    true
  );

  // ==================== 2. Page Title / URL Meta Sync ====================
  let lastMetaDigest = "";
  let metaTimer = null;

  function syncPageMeta(force) {
    try {
      const curUrl = location.href;
      const curTitle = cleanText(document.title || "", 120);
      const metaKey = curUrl + "|" + curTitle;
      if (force || metaKey !== lastMetaDigest) {
        lastMetaDigest = metaKey;
        const encoded = utf8ToBase64Url(JSON.stringify({ u: curUrl, t: curTitle }));
        sendBridge("page-meta", { d: encoded });
      }
    } catch (_) {}
  }

  function scheduleMetaSync(delayMs) {
    if (metaTimer) clearTimeout(metaTimer);
    metaTimer = setTimeout(function () {
      syncPageMeta(false);
    }, delayMs || 350);
  }

  function onReady() {
    scheduleMetaSync(300);
    try {
      const mo = new MutationObserver(function () {
        scheduleMetaSync(500);
      });
      if (document.body) {
        mo.observe(document.body, { childList: true, subtree: true });
      }
    } catch (_) {}

    let prevHref = location.href;
    setInterval(function () {
      if (location.href !== prevHref) {
        prevHref = location.href;
        scheduleMetaSync(300);
      }
    }, 600);
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", onReady, { once: true });
  } else {
    onReady();
  }
})();
