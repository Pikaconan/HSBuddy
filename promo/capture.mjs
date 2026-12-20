import { createServer } from "vite";
import { chromium } from "playwright-core";
import { resolve } from "node:path";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import react from "@vitejs/plugin-react";
import tailwind from "@tailwindcss/vite";
fs.mkdirSync("cache", { recursive: true });
execFileSync("node_modules/@ffmpeg-installer/win32-x64/ffmpeg.exe", [
  "-loglevel",
  "error",
  "-y",
  "-f",
  "lavfi",
  "-i",
  "color=c=0x081322:s=320x180:r=1:d=390",
  "-c:v",
  "libvpx",
  "-g",
  "2",
  "cache/placeholder.webm",
]);
const server = await createServer({
  root: resolve(".."),
  configFile: false,
  plugins: [
    {
      name: "demo",
      enforce: "pre",
      resolveId(id) {
        if (id.endsWith("/lib/tauri")) return resolve("demo.js");
      },
    },
    react(),
    tailwind(),
  ],
  server: { host: "127.0.0.1", port: 16155, hmr: false },
});
await server.listen();
const base = server.resolvedUrls.local[0];
const browser = await chromium.launch({ channel: "chrome" });
const page = await browser.newPage({
  viewport: { width: 1160, height: 760 },
  deviceScaleFactor: 2,
  locale: "zh-CN",
  timezoneId: "Asia/Shanghai",
});
page.setDefaultTimeout(2400);
page.on("pageerror", (e) => console.log("ERROR", e.message));
page.on("console", (m) => {
  if (m.type() === "error") console.log(m.text().slice(0, 180));
});
await page.clock.setFixedTime(new Date("2026-12-17T10:05:00Z"));
await page.route("**/*", (r) => {
  const u = r.request().url();
  if (u.startsWith(base)) return r.continue();
  // Original abstract facets fill the thumbnail slots without network requests.
  const i = Number(u.match(/DEMO_(\d+)/)?.[1] || 0),
    h = [204, 186, 254, 213, 166, 318, 36][i % 7];
  return r.fulfill({
    contentType: "image/svg+xml",
    body:
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 70"><defs><linearGradient id="a" x2="1" y2="1"><stop stop-color="#101735"/><stop offset=".62" stop-color="hsl(' +
      h +
      ',82%,54%)"/><stop offset="1" stop-color="#0c172a"/></linearGradient></defs><path fill="url(#a)" d="M0 0H200V70H0Z"/><g transform="translate(' +
      (i % 5) * 9 +
      ' 0)"><circle fill="#fff" opacity=".7" cx="105" cy="24" r="14"/><path fill="#a8e5ff" opacity=".75" d="M0 70L73 27L90 40L136 7L210 70"/><path fill="#051226" opacity=".8" d="M0 70L90 30L125 60L165 26L220 70"/><path fill="#fff" opacity=".4" d="M70 70L136 7L118 42Z"/></g></svg>',
  });
});
const delay = (t) => page.waitForTimeout(t);
const exact = (s) => page.getByText(s, { exact: true }).first();
const click = async (l) => {
  await (typeof l === "string" ? exact(l) : l).click({ force: true });
  await delay(135);
};
const nav = async (s) => click(page.locator("nav").getByText(s, { exact: true }));
const focus = async (l) => {
  await l.evaluate((el) => el.scrollIntoView({ block: "center" }));
  await delay(120);
};
const meta = {};
async function snap(name) {
  await delay(105);
  const info = await page.evaluate(() => {
    const rect = (el) => {
      const { x, y, width: w, height: h } = el.getBoundingClientRect();
      return [x, y, w, h].map(Math.round);
    };
    const elts = [
      ...document.querySelectorAll("button,select,input,video,.glass-panel,nav,main h2"),
    ].filter((el) => {
      const [x, y, w, h] = rect(el);
      return w && h && y >= 0 && y < innerHeight;
    });
    return {
      items: elts.map((el) => [
        el.tagName === "VIDEO"
          ? "video"
          : el.classList.contains("glass-panel")
            ? "panel"
            : el.title || el.placeholder || el.innerText.trim().replace(/\s+/g, " ").slice(0, 30),
        ...rect(el),
      ]),
      text: document.body.innerText,
    };
  });
  if (!info.text || /页面渲染出现异常|NaN|录像加载失败/.test(info.text))
    throw Error(info.text.slice(0, 600));
  meta[name] = info;
  fs.writeFileSync("cache/shots.json", JSON.stringify(meta, null, 2));
  await page.screenshot({
    path: "cache/" + name + ".png",
    omitBackground: true,
    animations: "disabled",
  });
  console.log(name, info.text.length);
}
try {
  await page.goto(base);
  await page.locator("nav").waitFor({ timeout: 15000 });
  // Simplify the promotional captures only. Production navigation is unchanged.
  await page.addStyleTag({ content: `
    nav button:nth-child(2), .apple-subtle:has(select[title="留牌数据段位筛选"]) { display:none!important }
  ` });
  await delay(420);
  await snap("light");
  await click("深色");
  await snap("dark");
  await snap("deck");
  await click("复制");
  await snap("copy");
  await nav("战绩统计");
  await snap("stats");
  await focus(page.getByText("各职业胜率矩阵", { exact: false }).first());
  await snap("matrix");
  await click("对局记录");
  await snap("matches");
  await click("回放");
  await page.locator("video").waitFor();
  await page.locator("video").evaluate((v) => v.pause());
  await snap("replay");
  await click("回合 8 · 对手");
  await snap("jump");
  await page.keyboard.press("Escape");
  await delay(200);
  await click("录像管理");
  await snap("recordings");
  await nav("最新资讯");
  await snap("news");
  for (const [i, ch] of ["旅法师营地", "网易大神"].entries()) {
    await click(ch);
    await snap("news" + i);
  }
  await page.locator('input[placeholder*="搜索资讯"]').fill("卡组");
  await snap("search");
  await nav("战网账号");
  await snap("account");
  await focus(exact("切换此号"));
  await snap("account2");
  await nav("系统设置");
  await page.locator("main").evaluate((el) => (el.scrollTop = 0));
  await snap("settings");
  await focus(exact("1080p 流畅"));
  await snap("rec");
  await click("HEVC (H.265)");
  await snap("hevc");
  await focus(page.getByText("自动跟随炉石传说窗口").first());
  await snap("size");
  await page.locator("input[type=range]").first().fill("1.2");
  await snap("large");
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto(base + "overlay.html");
  await delay(520);
  const play = async (key, ...args) => {
    await page.evaluate((a) => window.playState(...a), args);
    await snap(key);
  };
  await play("board", "PLAYING");
  await play("draw", "PLAYING", 19);
  await click(page.getByText(/墓地 \(/).first());
  await snap("grave");
  await click("牌库/手牌");
  for (const [i, n] of [10, 6, 3, 0].entries()) await play("hit" + i, "PLAYING", 19, n, 10 - i);
  await play("secret", "PLAYING", 19, 0, 72, 1);
  await play("discover", "PLAYING", 19, 0, 71, 2);
} catch (e) {
  console.error(e.message, (await page.locator("body").innerText()).slice(0, 480));
  process.exitCode = 1;
} finally {
  await browser.close();
  await server.close();
}
