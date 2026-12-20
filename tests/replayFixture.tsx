import React from "react";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { ReplayVideoModal } from "../src/components/ReplayVideoModal";

declare global {
  interface Window {
    showReplay: (id?: string) => void;
    closedReplay?: boolean;
  }
}

const mount = document.createElement("div");
document.body.appendChild(mount);
const root = createRoot(mount);

// The same synthetic session is used for simulated media errors and for
// manual/native playback checks against a real, unlinked recording.
window.showReplay = (id = "fixture") => {
  const recording = {
    id, filePath: "private-test-path", durationSec: 70, fileSizeBytes: 42000000,
    width: 1280, height: 720, fps: 60, hasAudio: true, pinned: false, compressed: false, createdAt: 0,
    markers: [5, 30, 55].map((offsetSec, turn) => ({
      offsetSec, turn, phase: "PLAYING", label: "测试回合 " + turn, isPlayerTurn: turn % 2 === 0,
    })),
  };
  flushSync(() => root.render(
    <ReplayVideoModal
      match={{ id: "test", turns: 3, playedAt: 0, wentFirst: true, durationSec: 60, result: "WIN", playerClass: "MAGE", opponentClass: "DRUID", gameFormat: "STANDARD" }}
      recording={recording}
      onClose={() => { window.closedReplay = true; }}
      onUpdated={() => {}}
    />
  ));
};
window.showReplay();
