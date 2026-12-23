import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const bundle = await build({
  entryPoints: ["tests/replayFixture.tsx"], bundle: true, jsx: "automatic",
  minify: true, write: false, define: { "process.env.NODE_ENV": '"production"' },
});

test("replay handles seeks, missing files, retry, codec errors and replacement", async () => {
  const browser = await chromium.launch({ channel: process.env.HEARTHLENS_TEST_BROWSER || process.env.HSBUDDY_TEST_BROWSER || "chrome" });
  try {
    const page = await browser.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    page.setDefaultTimeout(10000);
    await page.route("**/*", route => {
      if (route.request().isNavigationRequest()) {
        return route.fulfill({ contentType: "text/html", body: "<body></body>" });
      }
      // Simulate the media element lifecycle without server, codecs or local files.
      if (route.request().resourceType() !== "media") return route.abort();
    });
    await page.goto("http://fixture.invalid/");
    await page.evaluate(() => {
      window.statusCode = 200;
      window.fetch = async (_, init) => {
        if (init.method !== "HEAD") throw Error("Unexpected network request");
        if (window.delayHead) return window.delayHead;
        return new Response(null, { status: window.statusCode });
      };
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd) => {
          if (cmd === "compress_recording" || cmd === "delete_recording") throw Error("busy");
        },
      };
      Object.defineProperties(HTMLMediaElement.prototype, {
        currentTime: {
          get() { return this.position || 0; },
          set(value) { this.position = value; },
        },
        readyState: { get() { return this.ready || 0; } },
        duration: { get() { return this.lengthSec ?? NaN; } },
        paused: { get() { return !this.running; } },
        error: { get() { return this.failure; } },
      });
      HTMLMediaElement.prototype.play = async function () {
        this.running = true;
        this.dispatchEvent(new Event("play"));
      };
      HTMLMediaElement.prototype.pause = function () {
        this.running = false;
        this.dispatchEvent(new Event("pause"));
      };
    });
    await page.addScriptTag({ content: bundle.outputFiles[0].text });
    const video = page.locator("video");
    const progress = page.getByLabel("播放进度");
    const marker = page.getByRole("button", { name: /测试回合 2/ });
    const retry = page.getByRole("button", { name: "重新加载" });
    const alert = page.getByRole("alert");
    const metadata = () => video.evaluate(v => {
      v.ready = 4;
      v.lengthSec = 60;
      v.dispatchEvent(new Event("loadedmetadata"));
    });
    const fail = (status, code) => video.evaluate((v, [status, code]) => {
      window.statusCode = status;
      v.failure = { code };
      v.dispatchEvent(new Event("error"));
    }, [status, code]);
    assert.equal(await page.locator('[aria-current="step"]').count(), 0);
    await marker.click();
    await metadata();
    await page.waitForSelector('input[aria-label="播放进度"][max="60"]');
    assert.equal(await video.evaluate(v => v.currentTime), 55);
    await page.evaluate(() => document.activeElement.blur());
    await page.keyboard.press("ArrowRight");
    assert.equal(await video.evaluate(v => v.currentTime), 60);
    await page.keyboard.press("ArrowLeft");
    assert.equal(await video.evaluate(v => v.currentTime), 55);
    await page.getByLabel("播放音量").focus();
    await page.keyboard.press("ArrowLeft");
    assert.equal(await video.evaluate(v => v.currentTime), 55);
    await fail(404, 4);
    await page.getByText(/找不到录像文件/).waitFor();
    assert.equal(await progress.isDisabled(), true);
    assert.equal(await marker.isDisabled(), true);
    assert.equal(await page.getByText(/private-test-path/).count(), 0);
    await retry.click();
    await metadata();
    assert.match(await video.getAttribute("src"), /fixture\?v=1$/);
    assert.equal(await video.evaluate(v => v.currentTime), 55);
    for (const [status, code, text] of [[422, 4, /为空/], [503, 2, /占用/], [200, 3, /HEVC/]]) {
      await fail(status, code);
      await alert.filter({ hasText: text }).waitFor();
      await retry.click();
      await metadata();
    }
    await page.evaluate(() => {
      window.delayHead = new Promise(resolve => { window.release = resolve; });
    });
    await fail(404, 2);
    await retry.click();
    await metadata();
    await page.evaluate(() => window.release(new Response(null, { status: 404 })));
    await page.getByTitle("使用本机 FFmpeg 手动压缩体积").click();
    await page.getByText(/压缩失败/).waitFor();
    await metadata();
    assert.equal(await video.evaluate(v => v.currentTime), 55);
    await page.getByTitle("删除该录像文件（保留文字战绩）").click();
    await page.getByText(/删除失败/).waitFor();
    await metadata();
    assert.equal(await video.evaluate(v => v.currentTime), 55);
    await page.evaluate(() => window.showReplay("next"));
    await metadata();
    assert.equal(await video.evaluate(v => v.currentTime), 0);
    assert.equal(await alert.count(), 0);
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});
