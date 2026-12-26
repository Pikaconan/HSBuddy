// Replay the local Rust example's synthetic trace through the actual React components.
// No user profile, real game data or remote documents are involved.
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";

const bundle = await build({
  stdin: {
    contents: `
      import React from "react";
      import { createRoot } from "react-dom/client";
      import { flushSync } from "react-dom";
      import App from "./src/App";
      import Overlay from "./src/overlay/OverlayApp";
      window.flush = flushSync;
      createRoot(document.getElementById("root")).render(window.label === "main" ? <App/> : <Overlay/>);
    `,
    resolveDir: process.cwd(),
    loader: "tsx",
  },
  bundle: true,
  minify: true,
  write: false,
  define: { "process.env.NODE_ENV": '"production"' },
  plugins: [{
    name: "count-commits",
    setup(builder) {
      builder.onLoad({ filter: /[\\/](Overlay)?App\.tsx$/ }, ({ path }) => ({
        loader: "tsx",
        contents: readFileSync(path, "utf8").replace(/export const (Overlay)?App: React.FC = \(\) => \{/,
          "$& React.useLayoutEffect(() => { window.commits++; });"),
      }));
    },
  }],
});

export async function replay(trace, verifyOverlay, verifyMain) {
  const browser = await chromium.launch({ channel: process.env.HEARTHLENS_TEST_BROWSER || process.env.HSBUDDY_TEST_BROWSER || "chrome" });
  try {
    for (const label of ["main", "overlay"]) {
      const page = await browser.newPage();
      const errors = [];
      page.on("pageerror", (e) => errors.push(e.message));
      await page.route("**/*", (route) => route.request().isNavigationRequest()
        ? route.fulfill({ contentType: "text/html", body: '<div id="root"></div>' })
        : route.abort());
      await page.goto("https://fixture.invalid/");
      await page.evaluate(({ label, decks, initial, summary, mulligan, deferRead }) => {
        window.label = label;
        window.commits = 0;
        const listeners = {};
        window.queryLog = [];
        window.revision = 0;
        if (deferRead) window.deferRead = new Promise((resolve) => { window.releaseRead = resolve; });
        window.interactive = [];
        window.layoutPatches = [];
        window.mulliganQueries = [];
        window.gameListeners = [];
        const results = {
          get_settings: { revision: 0, recordingPrompted: true, themeMode: "light", overlayLocked: true, overlayPositionLocked: true },
          list_decks: decks, get_game_state: initial, get_game_summary: summary,
          list_matches: [], resolve_deck_cards: initial.playerDeck, list_deck_mulligan_guides: [],
          list_recordings_with_match: [],
          get_log_config_status: { configured: true, missingSections: [] }, get_card_db_status: { source: "local-cache" },
          get_match_stats: { totalGames: 0, byDeck: [], byOpponentClass: [], byFormat: [] }, get_recorder_status: { recording: false },
          get_fps_metrics: { monitoring: false }, lookup_mulligan_guide: mulligan ?? {},
        };
        window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
        window.__TAURI_INTERNALS__ = {
          transformCallback: (fn) => fn,
          invoke: async (command, args) => {
            if (command === "lookup_mulligan_guide") window.mulliganQueries.push(args);
            if (command === "get_settings" && window.deferRead) {
              const initialPrefs = results.get_settings;
              window.readPending = true;
              await window.deferRead;
              return initialPrefs;
            }
            if (command === "patch_settings" || command === "set_overlay_locked") {
              const patch = command === "patch_settings" ? args.patch : { overlayLocked: args.locked };
              if (patch.layout) window.layoutPatches.push(patch);
              if (window.failWrite) throw new Error("test write failure");
              const saved = { ...results.get_settings, ...patch, revision: ++window.revision };
              if (patch.layout) saved.layout = { ...results.get_settings.layout, ...patch.layout };
              results.get_settings = saved;
              if (window.delayWrite) await window.delayWrite;
              return saved;
            }
            if (command === "set_overlay_interactive") window.interactive.push(args.interactive);
            if (command === "plugin:event|listen") {
              if (args.event.startsWith("game-")) window.gameListeners.push([args.event, args.target.label]);
              if (!args.target.label || args.target.label === label) listeners[args.event] = args.handler;
              return 1;
            }
            if (command === "get_game_state" || command === "get_game_summary") window.queryLog.push(command);
            return results[command] ?? null;
          },
        };
        window.replay = (messages) => {
          const start = window.commits;
          let bytes = 0;
          for (const [event, json] of messages) {
            if (event === "overlay-settings-updated") {
              const settings = JSON.parse(json);
              if (settings.revision > window.revision) {
                window.revision = settings.revision;
                results.get_settings = settings;
              }
            }
            if (!listeners[event]) throw new Error("Missing listener " + event);
            bytes += new TextEncoder().encode(json).length;
            window.flush(() => listeners[event]({ payload: JSON.parse(json) }));
          }
          return { commits: window.commits - start, bytes };
        };
      }, {
        label, initial: trace.initial, summary: trace.summary, deferRead: trace.deferRead,
        decks: [trace.deck, ...(trace.otherDecks ?? [])], mulligan: trace.mulligan,
      });
      await page.addScriptTag({ content: bundle.outputFiles[0].text });
      await page.waitForFunction(() => window.queryLog.length && window.commits >= 2, null, { timeout: 15000 });
      const compact = label === "main";
      const event = compact ? "game-summary-updated" : "game-state-updated";
      const query = compact ? "get_game_summary" : "get_game_state";
      assert.deepEqual(await page.evaluate(() => window.gameListeners), [[event, label]]);
      for (const { name, frames, summaries } of trace.scenarios) {
        const messages = (compact ? summaries : frames).map((data) => [
          event, JSON.stringify(data),
        ]);
        const stats = await page.evaluate((list) => window.replay(list), messages);
        assert.equal(stats.commits, messages.length);
        console.log(label, name, "deliveries", messages.length, "bytes", stats.bytes, "commits", stats.commits);
        const end = frames.at(-1);
        if (compact) {
          const locked = page.getByTitle("对局中不可删除正在追踪的卡组");
          assert.equal(await locked.count(), end.inGame ? 1 : 0);
          if (end.inGame) assert.ok(await locked.isDisabled());
          if (trace.otherDecks?.length) {
            assert.equal(await page.getByText("当前追踪", { exact: true }).count(), 1);
            assert.equal(await page.getByRole("button", { name: "设为当前" }).count(), 0);
            const otherDelete = page.getByTitle("删除卡组");
            assert.equal(await otherDelete.count(), end.inGame ? trace.otherDecks.length : trace.otherDecks.length + 1);
          }
        } else if (end.inGame) {
          const timer = end.turnSecondsRemaining + "s/" + end.turnDuration + "s";
          assert.equal(await page.getByText(timer, { exact: true }).count(), 1);
        }
      }
      if (compact && verifyMain) await verifyMain(page);
      if (!compact && verifyOverlay) await verifyOverlay(page);
      assert.deepEqual(await page.evaluate(() => window.queryLog), [query]);
      assert.deepEqual(errors, []);
      await page.close();
    }
  } finally {
    await browser.close();
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  await replay(JSON.parse(readFileSync("src-tauri/target/game-updates.json", "utf8")));
}
