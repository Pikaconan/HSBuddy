// Original instrumental score. 120 BPM, four-bar phrases, 48 kHz stereo.
import fs from "node:fs";
const rate = 48000,
  duration = 76,
  frames = rate * duration,
  tau = 2 * Math.PI;
const left = new Float32Array(frames),
  right = new Float32Array(frames);
let seed = 311;
const noise = () => (seed = (Math.imul(seed, 1664525) + 1013904223) | 0) / 2147483648;
function sound(start, len, pan, synth) {
  const a = Math.sqrt((1 - pan) / 2),
    b = Math.sqrt((1 + pan) / 2);
  for (let i = 0, j = Math.round(start * rate); i < len * rate && j < frames; i++, j++) {
    const t = i / rate,
      v = synth(t, t / len) * Math.min(1, (len - t) * 150);
    left[j] += a * v;
    right[j] += b * v;
  }
}
function note(at, pitch, len, gain, pan, type) {
  const w = tau * 440 * 2 ** ((pitch - 69) / 12);
  sound(at, len, pan, (t, u) => {
    const p = w * t;
    if (type === "pad")
      return (
        gain *
        Math.sin(Math.PI * u) ** 1.5 *
        (Math.sin(p) + 0.43 * Math.sin(1.003 * p) + 0.16 * Math.sin(2 * p))
      );
    if (type === "bass")
      return (
        gain *
        Math.min(1, t * 44) *
        Math.exp(-2.8 * u) *
        (Math.sin(p) + 0.3 * Math.sin(2 * p) + 0.09 * Math.sin(3 * p))
      );
    return (
      gain *
      (1 - Math.exp(-t * 250)) *
      Math.exp(-4.7 * u) *
      (Math.sin(p + 0.62 * Math.sin(2 * p) * Math.exp(-14 * t)) +
        0.27 * Math.sin(2.003 * p) +
        0.1 * Math.sin(3 * p))
    );
  });
}
const harmony = [
  [38, 57, 60, 64, 65],
  [34, 53, 57, 60, 62],
  [41, 53, 57, 60, 67],
  [36, 55, 60, 62, 64],
];
const motif = [0, 2, 4, 3, 2, 1, 3, 2];
for (let bar = 0; bar < 37; bar++) {
  const at = 2 * bar,
    chord = bar === 36 ? harmony[0] : harmony[[0, 1, 2, 3, 0, 1, 3, 2][bar % 8]];
  const drive = at >= 14 && at < 34,
    quiet = at < 4 || at >= 64 || at === 34;
  chord.slice(1).forEach((p, i) => note(at - 0.0 + i * 0.024, p, 3.1, 0.049, i * 0.5 - 0.76, "pad"));
  note(at, chord[0] - 12, quiet ? 2.6 : 1.5, 0.24, 0, "bass");
  if (!quiet) note(at + 1.25, chord[0], 0.74, 0.12, 0, "bass");
  for (let k = 0; k < 8; k++) {
    if ((quiet && k > 2) || (!drive && ![0, 3, 5, 6].includes(k))) continue;
    const p = chord[motif[(k + (bar % 4) * 2) % 8] || 1] + (k === 6 || k === 0 ? 12 : 0);
    note(at + k * 0.25, p, 1.15, k === 0 ? 0.112 : 0.068, k % 2 ? -0.3 : 0.32);
    note(at + k * 0.25 + 0.375, p, 1.3, 0.023, k % 2 ? 0.65 : -0.68);
  }
  if (quiet) continue;
  for (const offset of drive ? [0, 0.5, 1, 1.5] : [0, 1]) {
    sound(
      at + offset,
      0.37,
      0,
      (t) => 0.45 * Math.exp(-12 * t) * Math.sin(tau * (49 * t + 2.1 * (1 - Math.exp(-54 * t)))),
    );
  }
  for (const offset of [0.5, 1.5]) {
    let prev = 0;
    sound(at + offset, 0.19, -0.13, (t) => {
      prev = 0.56 * prev + 0.44 * noise();
      return 0.21 * prev * Math.exp(-24 * t) + 0.08 * Math.sin(1150 * t) * Math.exp(-41 * t);
    });
  }
  for (let i = 0; i < 4; i++) {
    let prev = 0;
    sound(at + 0.25 + i * 0.5, 0.116, i % 2 ? 0.42 : -0.42, (t) => {
      const v = noise(),
        d = v - prev;
      prev = v;
      return d * 0.049 * Math.exp(-42 * t);
    });
  }
}
for (const at of [1.5, 4, 10, 14, 18, 23, 27, 30, 33, 37, 42, 46, 50, 54, 60, 64, 66, 69]) {
  let smooth = 0;
  sound(at - 0.55, 0.82, 0.15, (t, u) => {
    smooth = 0.925 * smooth + 0.075 * noise();
    return smooth * 0.46 * Math.sin(Math.PI * u) ** 3;
  });
}
for (const at of [
  8, 12.5, 19.5, 21.5, 27.75, 28.5, 29.25, 31.5, 42, 43.5, 46, 47.5, 51, 52, 53, 61.5, 63.33,
]) {
  sound(at, 0.088, 0.05, (t) => Math.exp(-69 * t) * (0.105 * Math.sin(tau * 1590 * t) + 0.14 * noise()));
  note(at, at > 27 && at < 30 ? 50 : 86, 0.22, 0.057, 0.25);
}
for (const at of [2, 14, 34, 47.5, 69])
  [74, 81, 88].forEach((p, i) => note(at + i * 0.12, p, 2.8, 0.095, i * 0.45 - 0.45));
const bytes = Buffer.alloc(frames * 4);
let peak = 0;
for (let i = 0; i < frames; i++) {
  const fade = Math.min(1, (frames - i) / rate / 2.1, i / rate / 0.65);
  for (const [ch, track] of [left, right].entries()) {
    const v = Math.tanh(track[i] * 1.78) * fade;
    peak = Math.max(peak, Math.abs(v));
    bytes.writeInt16LE(Math.round(v * 30000), i * 4 + ch * 2);
  }
}
fs.mkdirSync("cache", { recursive: true });
fs.writeFileSync("cache/score.pcm", bytes);
console.log("Stereo peak:", (peak * 30000) / 32768);
