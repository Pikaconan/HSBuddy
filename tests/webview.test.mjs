import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";

const asset = (file) => readFileSync(new URL("../src-tauri/assets/" + file, import.meta.url), "utf8");
const metaScript = (cfg) => asset("meta_inject.js")
  .replace("__HEARTHLENS_INITIAL_CONFIG__", JSON.stringify(cfg))
  .replace("__HEARTHLENS_INJECTED_CSS__", JSON.stringify(asset("meta_inject.css")))
  .replace("__HEARTHLENS_CARD_DICT__", "{}");
const initial = { seq: 1, enhancedStyle: true, translateZh: true };
const changed = { seq: 3, enhancedStyle: false, translateZh: false };
const site = "https://www.hsguru.com/";
let browser;

before(async () => {
  browser = await chromium.launch({ channel: process.env.HEARTHLENS_TEST_BROWSER || process.env.HSBUDDY_TEST_BROWSER || "chrome" });
});
after(async () => { await browser?.close(); });

// Only synthetic HTML is served. No requests reach the sites or a user profile.
async function fixture(t, init, body = "<nav>Decks</nav>") {
  const page = await browser.newPage({ colorScheme: "dark", serviceWorkers: "block" });
  t.after(() => page.close());
  page.setDefaultTimeout(10000);
  await page.route("**/*", (route) => route.request().resourceType() === "document"
    ? route.fulfill({ contentType: "text/html", body: "<!doctype html><html><head></head><body>" + body + "</body></html>" })
    : route.abort());
  // Tauri normally consumes the custom protocol without navigating the page.
  const content = init.replaceAll("window.location.href =", "window.lastHostMessage =");
  await page.addInitScript({ content });
  return page;
}

const configure = (page, cfg) => page.evaluate((next) => window.__HEARTHLENS_META__.setConfig(next), cfg);
async function checkMeta(page, enhanced, translated) {
  assert.deepEqual(await page.evaluate(() => [
    document.documentElement.classList.contains("hearthlens-enhanced"),
    document.querySelector("nav").textContent,
    document.querySelectorAll("#hearthlens-meta-style").length,
  ]), [enhanced, translated ? "卡组榜" : "Decks", 1]);
}

test("meta keeps the latest settings across reload, back and forward", async (t) => {
  const page = await fixture(t, metaScript(initial));
  await page.goto(site);
  await checkMeta(page, true, true);
  await configure(page, changed);
  await checkMeta(page, false, false);
  await page.reload();
  await checkMeta(page, false, false);
  await page.goto(site + "decks");
  await configure(page, { ...changed, seq: 4, translateZh: true });
  await page.goBack();
  await checkMeta(page, false, true);
  await page.goForward();
  await checkMeta(page, false, true);
});

test("meta rejects late settings, restores removed CSS and resyncs after navigation", async (t) => {
  const page = await fixture(t, metaScript(initial));
  await page.goto(site);
  await configure(page, changed);
  await configure(page, { ...initial, seq: 2 });
  await checkMeta(page, false, false);
  // d0nkey uses separate sessionStorage. Emulate the native finished-load update.
  await page.goto("https://www.d0nkey.top/decks");
  await configure(page, { ...changed, seq: 5, enhancedStyle: true });
  await checkMeta(page, true, false);
  await page.evaluate(() => {
    document.getElementById("hearthlens-meta-style").remove();
    document.documentElement.classList.remove("hearthlens-enhanced");
  });
  await page.waitForFunction(() => document.getElementById("hearthlens-meta-style"));
  await checkMeta(page, true, false);
});

test("meta accepts a newer bootstrap before DOM ready and on recreation", async (t) => {
  const page = await fixture(t, metaScript(initial) + "\n" + metaScript(changed));
  await page.goto(site);
  await checkMeta(page, false, false);
  await configure(page, { ...initial, seq: 6 });
  await page.close();
  const rebuilt = await fixture(t, metaScript({ ...changed, seq: 7 }));
  await rebuilt.goto(site);
  await checkMeta(rebuilt, false, false);
});

test("meta ignores stale cache, handles history restoration and accepts updates without storage", async (t) => {
  const page = await fixture(t, metaScript(changed));
  await page.goto(site);
  await page.evaluate((old) => sessionStorage.setItem("__hearthlens_meta_cfg_v1", JSON.stringify(old)), initial);
  await page.reload();
  await checkMeta(page, false, false);
  await page.evaluate((next) => {
    sessionStorage.setItem("__hearthlens_meta_cfg_v1", JSON.stringify(next));
    window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }));
  }, { ...initial, seq: 4 });
  await checkMeta(page, true, true);
  await page.evaluate(() => {
    Object.defineProperty(window, "sessionStorage", { get() { throw new Error("disabled"); } });
    document.documentElement.classList.remove("hearthlens-enhanced");
  });
  await page.waitForFunction(() => document.documentElement.classList.contains("hearthlens-enhanced"));
  await configure(page, { ...changed, seq: 5 });
  await checkMeta(page, false, false);
});

test("meta stays passive on a verification page and outside the supported origins", async (t) => {
  const page = await fixture(t, metaScript(initial), '<div id="challenge-form">Fixture</div>');
  for (const url of [site, "https://example.invalid/", site + "cdn-cgi/fixture"]) {
    await page.goto(url);
    assert.equal(await page.evaluate(() => Boolean(window.__HEARTHLENS_META__ ||
      document.getElementById("hearthlens-meta-style"))), false);
  }
});

test("news follows system theme, repairs hydration and rejects stale updates", async (t) => {
  const cfg = { seq: 1, themeMode: "system", appIsDark: null, newsDarkWeb: true };
  const page = await fixture(t, asset("news_inject.js").replace("__HEARTHLENS_NEWS_CONFIG__", JSON.stringify(cfg)));
  for (const url of ["https://hs.blizzard.cn/news/", "https://www.iyingdi.com/", "https://ds.163.com/"]) {
    await page.goto(url);
    const dark = async () => page.waitForSelector('html[data-hearthlens-news-dark="1"]', { state: "attached" });
    await dark();
    await page.evaluate(() => {
      document.documentElement.removeAttribute("data-hearthlens-news-dark");
      document.getElementById("hearthlens-news-dark-style").remove();
    });
    await dark();
    assert.equal(await page.locator("#hearthlens-news-dark-style").count(), 1);
    await page.emulateMedia({ colorScheme: "light" });
    await page.waitForFunction(() => !document.documentElement.hasAttribute("data-hearthlens-news-dark"));
    await page.emulateMedia({ colorScheme: "dark" });
    await dark();
    await page.evaluate((cfg) => {
      window.__HEARTHLENS_NEWS__.setConfig({ ...cfg, seq: 3, newsDarkWeb: false });
      window.__HEARTHLENS_NEWS__.setConfig({ ...cfg, seq: 2 });
    }, cfg);
    assert.equal(await page.locator("html").getAttribute("data-hearthlens-news-dark"), null);
    await page.reload();
    assert.equal(await page.locator("html").getAttribute("data-hearthlens-news-dark"), null);
  }
});
