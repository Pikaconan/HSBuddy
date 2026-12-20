import { createCanvas, loadImage, Path2D } from "@napi-rs/canvas";
import QRCode from "qrcode";
import fs from "node:fs";
export const url = "https://github.com/Pikaconan/HSBuddy/releases";
export const qr = await QRCode.create(url, { errorCorrectionLevel: "Q" });
export const W = 1920,
  H = 1080;
const shots = JSON.parse(fs.readFileSync("cache/shots.json"));
export const pics = {};
for (const key of Object.keys(shots)) pics[key] = await loadImage("cache/" + key + ".png");
export const canvas = createCanvas(W, H);
export let c = canvas.getContext("2d");
export const white = "#f4f8ff",
  blue = "#67c3ff",
  gray = "#9eb2cf",
  tau = Math.PI * 2;
export const sat = (x) => Math.min(1, Math.max(0, x));
export function ease(x) {
  x = sat(x);
  return x * x * (3 - 2 * x);
}
export const mix = (a, b, t) => a + (b - a) * t;
export function group(fn, x = 0, y = 0, s = 1, alpha = 1, angle = 0) {
  if (alpha <= 0 || s === 0) return;
  c.save();
  c.globalAlpha *= sat(alpha);
  c.translate(x, y);
  c.scale(s, s);
  c.rotate(angle);
  fn();
  c.restore();
}
export function box(x, y, w, h, r, color, border, lw = 1) {
  c.beginPath();
  c.roundRect(x, y, w, h, r);
  if (color) {
    c.fillStyle = color;
    c.fill();
  }
  if (border) {
    c.strokeStyle = border;
    c.lineWidth = lw;
    c.stroke();
  }
}
export function poly(pts, color) {
  c.beginPath();
  for (let i = 0; i < pts.length; i += 2) c.lineTo(pts[i], pts[i + 1]);
  c.closePath();
  c.fillStyle = color;
  c.fill();
}
export function text(str, x, y, size = 24, color = white, bold = 500, align = "left") {
  c.font = bold + " " + size + 'px "Segoe UI","Microsoft YaHei UI"';
  c.fillStyle = color;
  c.textAlign = align;
  c.textBaseline = "middle";
  c.fillText(str, x, y);
}
export function grad(x, y, X, Y, ...colors) {
  const g = c.createLinearGradient(x, y, X, Y);
  colors.forEach((v, i) => g.addColorStop(i / (colors.length - 1), v));
  return g;
}
export function halo(x, y, r, col) {
  const g = c.createRadialGradient(x, y, 0, x, y, r);
  g.addColorStop(0, col);
  g.addColorStop(1, col.slice(0, 7) + "00");
  c.fillStyle = g;
  c.fillRect(x - r, y - r, r * 2, r * 2);
}
export function brand(x, y, size) {
  group(
    () => {
      box(-12, -12, 24, 24, 6, white);
      group(() => box(-5.75, -7.5, 11.5, 15, 2.4, "#070d1847"), 1.25, -1.3, 1, 1, 0.14);
      box(-7, -7.5, 11.8, 15.2, 2.5, "#080d16");
    },
    x,
    y,
    size / 24,
  );
}
export function code(x, y, px) {
  const n = qr.modules.size;
  box(x, y, px * (n + 8), px * (n + 8), px * 2, "#ffffff");
  c.fillStyle = "#050b16";
  for (let j = 0; j < n; j++)
    for (let i = 0; i < n; i++)
      if (qr.modules.get(j, i)) c.fillRect(x + (4 + i) * px, y + (4 + j) * px, px, px);
}
export function stage(w, h, fn) {
  const old = c,
    s = createCanvas(w, h);
  c = s.getContext("2d");
  fn();
  c = old;
  return s;
}
const bg = stage(W, H, () => {
  c.fillStyle = grad(0, 0, 1920, 1080, "#0c1628", "#050916", "#050711");
  c.fillRect(0, 0, W, H);
  halo(1340, 450, 1080, "#115beb65");
  halo(1890, 850, 730, "#5545ca4d");
  halo(480, 50, 680, "#0787ce23");
  for (let y = 18; y < H; y += 34)
    for (let x = 12; x < W; x += 34) {
      c.fillStyle = "#c5dbff11";
      c.fillRect(x, y, 1.5, 1.5);
    }
  for (let i = 0; i < 5; i++) {
    c.beginPath();
    c.ellipse(1370, 540, 1040 + i * 50, 470 + i * 28, -0.48, 0, tau);
    c.strokeStyle = "#80bdff13";
    c.lineWidth = 1.3;
    c.stroke();
  }
});
export function background(t) {
  c.drawImage(bg, 0, 0);
  for (let i = 0; i < 50; i++) {
    const x = (i * 539.83 + 12 * t) % 1920,
      y = 540 + 510 * Math.sin(i * 885 + 0.16 * t);
    c.fillStyle = i % 3 ? "#95c6ff52" : "#b2e6ff86";
    c.fillRect(x, y, (i % 3) + 1, (i % 3) + 1);
  }
}
// A foil card back built from facets and orbital engravings.
function makeCard(hot) {
  return stage(320, 448, () => {
    const pal = hot
      ? ["#ffb4b8", "#eb6282", "#954779", "#391634"]
      : ["#adf7ff", "#46baff", "#385cfb", "#0d1d62"];
    const [a, b, d, e] = pal;
    box(2, 2, 316, 444, 27, grad(23, 14, 269, 438, a, d, e, b));
    box(6, 6, 308, 436, 24, grad(0, 0, 290, 480, e, "#080f22", e));
    box(18, 18, 284, 412, 15, null, grad(0, 0, 302, 430, a, e, b), 1.8);
    c.save();
    c.clip();
    halo(158, 226, 171, d + "96");
    for (let i = 0; i < 8; i++) {
      c.beginPath();
      c.ellipse(160, 224, 108 + i * 6, 108 - i * 6, 0.16 * i, 0, tau);
      c.strokeStyle = a + "51";
      c.stroke();
    }
    for (let k = 0; k < 4; k++)
      group(
        () => {
          poly([0, -196, 6, -160, 0, -149, -6, -160], a);
          box(-1, -150, 2, 42, 1, b);
        },
        160,
        224,
        1,
        0.88,
        (k * Math.PI) / 2,
      );
    poly([160, 116, 234, 224, 160, 332, 86, 224], b);
    poly([160, 116, 177, 224, 86, 224], a);
    poly([160, 116, 234, 224, 177, 224], grad(165, 116, 222, 201, "#ffffff", b));
    poly([86, 224, 177, 224, 160, 332], d);
    poly([160, 116, 134, 231, 86, 224], b);
    poly([134, 231, 177, 224, 160, 332], e);
    poly([160, 116, 177, 224, 134, 231], grad(160, 120, 164, 228, a, b));
    for (let i = 0; i < 140; i++) {
      c.fillStyle = a + "80";
      c.fillRect(160 + 140 * Math.sin(i * 776), 224 + 196 * Math.cos(i * 19.46), 2, 2);
    }
    c.restore();
  });
}
const cards = [makeCard(false), makeCard(true)];
export function card(x, y, h, angle = 0, hot = 0, turn = 0) {
  group(
    () => {
      // Project a rotating card as vertical strips with foreshortening.
      const img = cards[hot];
      if (Math.abs(turn) < 0.015) {
        c.drawImage(img, -160, -224);
        return;
      }
      const sn = Math.sin(turn),
        cs = Math.abs(Math.cos(turn));
      for (let i = -160; i < 160; i += 8) {
        const z = 950 / (950 - i * sn),
          z2 = 950 / (950 - (i + 8) * sn);
        c.drawImage(
          img,
          i + 160,
          0,
          8,
          448,
          i * cs * z,
          -224 * z,
          Math.max(0.1, cs * ((i + 8) * z2 - i * z) + 0.85),
          448 * z,
        );
      }
    },
    x,
    y,
    h / 448,
    1,
    angle,
  );
}
const felt = stage(1280, 720, () => {
  c.fillStyle = grad(0, 0, 0, 720, "#210e20", "#0a1327", "#082446");
  c.fillRect(0, 0, 1280, 720);
  halo(640, -50, 507, "#cb417653");
  halo(640, 760, 574, "#1a98ff63");
  for (let i = 0; i < 5; i++) {
    c.beginPath();
    c.ellipse(640, 360, 350 + i * 13, 195 + i * 9, 0, 0, tau);
    c.strokeStyle = "#78cfff21";
    c.lineWidth = 1;
    c.stroke();
  }
  for (let i = 0; i < 72; i++)
    group(() => box(0, -143, 1.5, i % 6 ? 5 : 13, 0, "#bfeaff40"), 640, 360, 1, 1, (i * tau) / 72);
  box(270, 359, 740, 2, 1, grad(270, 0, 1010, 0, "#4a9cf000", "#4a9cf06e", "#4a9cf000"));
  poly([640, 328, 662, 360, 640, 392, 618, 360], "#59aafa58");
  poly([640, 339, 653, 360, 640, 381, 627, 360], "#0d1c33");
});
export function arena(t, start = 45.75) {
  c.save();
  c.beginPath();
  c.rect(0, 0, 1280, 720);
  c.clip();
  c.drawImage(felt, 0, 0);
  for (let i = 0; i < 6; i++) {
    const d = i - 2.5;
    card(640 + d * 58, 695 + d * d * 4 + 4 * Math.sin(t * 1.7 + i), 160, d * 0.115);
    card(640 + d * 46, 4 - d * d * 3, 112, Math.PI - d * 0.09, 1);
  }
  for (let i = 0; i < 2; i++) {
    const top = i === 0,
      y = top ? 235 : 484;
    for (let j = 0; j < 2; j++) {
      const u = t - start,
        pulse = top
          ? [0, 0.75, 1.5].reduce(
              (p, b, k) => p + (j === (k ? 1 : 0) ? Math.sin(Math.PI * sat((u - b + 0.29) / 0.45)) : 0),
              0,
            )
          : 0;
      const x = 640 + (j - 0.5) * 175,
        dy = top ? 114 * pulse : 0;
      group(
        () => {
          card(0, 0, 172, 0, top ? 1 : 0);
          box(-23, 61, 46, 42, 15, "#0b1024", top ? "#ff769e" : blue, 2);
          text((top ? [4, 3] : [2, 3])[j] + "", 0, 80, 26, white, 700, "center");
        },
        x,
        y + dy + 3 * Math.sin(t * 2 + i + j),
        1 + 0.06 * pulse,
        top && u > (j ? 1.5 : 0) ? 0.48 : 1,
      );
      if (pulse > 0.8) halo(x, 360, 105, "#fff1d6cc");
    }
  }
  c.restore();
}
export function windowShot(img, x, y, w, alpha = 1, rot = 0) {
  const h = (w * img.height) / img.width;
  group(
    () => {
      box(-w / 2, -h / 2 + 19, w, h, 26, "#02040b70");
      box(-w / 2, -h / 2, w, h, 24, "#0a1123");
      c.save();
      c.clip();
      c.drawImage(img, -w / 2, -h / 2, w, h);
      c.restore();
      box(-w / 2, -h / 2, w, h, 24, null, "#9cc4ff63", 2);
    },
    x,
    y,
    1,
    alpha,
    rot,
  );
}
export function pointer(x, y, u) {
  group(
    () => {
      if (u > 0 && u < 0.5) {
        c.beginPath();
        c.arc(0, 0, 14 + 85 * u, 0, tau);
        c.strokeStyle = "rgba(88,198,255," + (1 - u * 2) + ")";
        c.lineWidth = 4;
        c.stroke();
      }
      const arrow = new Path2D("M0 0 L3 34 L12 26 L20 42 L27 39 L19 23 L31 22 Z");
      c.lineWidth = 4;
      c.strokeStyle = "#010614";
      c.stroke(arrow);
      c.fillStyle = "#fff";
      c.fill(arrow);
    },
    x,
    y,
    1 - 0.18 * Math.exp(-Math.pow(u * 14, 2)),
  );
}
