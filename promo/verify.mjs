import { spawnSync } from "node:child_process";
import { loadImage, createCanvas } from "@napi-rs/canvas";
import jsQR from "jsqr";
import assert from "node:assert/strict";
import fs from "node:fs";
const movie = "out/HSBuddy-Promo.mp4";
const ff = (...args) => {
  const r = spawnSync(
    "node_modules/@ffmpeg-installer/win32-x64/ffmpeg.exe",
    ["-hide_banner", "-nostats", "-xerror", ...args],
    { encoding: "utf8" },
  );
  assert.equal(r.status, 0, r.stderr);
  return r.stderr;
};
const log = ff(
  "-i",
  movie,
  "-vf",
  "blackdetect=d=0.016:pix_th=0.008:pic_th=0.995",
  "-af",
  "ebur128=peak=true:framelog=verbose",
  "-f",
  "null",
  "-",
);
console.log(
  log
    .split("\n")
    .filter((x) => /Duration:|frame=|black_start:|Stream #0:[01].*und.*(h264|aac)|LUFS|dBFS/.test(x))
    .join("\n"),
);
assert.match(log, /frame=\s*4560\b/);
assert.match(log, /1920x1080,.*60 fps/);
assert.match(log, /Audio: aac.*48000 Hz, stereo/);
assert.doesNotMatch(log, /black_start:/);
assert.match(log, /Duration: 00:01:16\.0\d/);
fs.mkdirSync("cache", { recursive: true });
ff("-ss", "73", "-i", movie, "-frames:v", "1", "-y", "cache/check.png");
for (const [file, w, h] of [
  ["cache/check.png", 1920, 1080],
  ["out/HSBuddy-Poster.png", 1440, 1920],
  ["out/HSBuddy-Cover.png", 1920, 1080],
]) {
  const img = await loadImage(file);
  assert.deepEqual([img.width, img.height], [w, h]);
  if (file.includes("Cover")) continue;
  const ctx = createCanvas(w, h).getContext("2d");
  ctx.drawImage(img, 0, 0);
  const data = jsQR(ctx.getImageData(0, 0, w, h).data, w, h)?.data;
  assert.equal(data, "https://github.com/Pikaconan/HSBuddy/releases");
  console.log(file, "QR", data);
}
