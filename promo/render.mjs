import fs from "node:fs";
import { spawn } from "node:child_process";
import { once } from "node:events";
import {
  canvas,
  c,
  pics,
  W,
  H,
  white,
  blue,
  gray,
  mix,
  sat,
  ease,
  background,
  group,
  halo,
  box,
  text,
  brand,
  code,
  card,
  arena,
  pointer,
  windowShot,
  stage,
  grad,
} from "./graphics.mjs";
fs.mkdirSync("out", { recursive: true });
const mode = process.argv[2];
// Start time, capture, cursor target on the previous capture, camera center + zoom.
const actions = [
  [4, "light", null, 580, 380, 1],
  [6.1, "light", null, 380, 560, 1.54],
  [8, "dark", [186, 699], 580, 380, 1],
  [10, "deck", null, 580, 380, 1],
  [11.2, "deck", null, 873, 278, 1.98],
  [12.5, "copy", [1090, 198], 889, 327, 1.9],
  [14, "board", null, 640, 360, 1],
  [18, "board", null, 1000, 528, 2.18],
  [19.5, "draw", null, 1010, 535, 2.36],
  [20.35, "draw", null, 1000, 170, 2.2],
  [21.5, "grave", [1180, 76], 978, 176, 2.08],
  [23, "draw", null, 255, 142, 2.48],
  [25, "draw", null, 215, 162, 2.9],
  [26.62, "draw", null, 640, 360, 1],
  [27, "hit0", null, 751, 196, 1.83],
  [27.75, "hit1", null, 751, 196, 1.83],
  [28.5, "hit2", null, 751, 196, 1.83],
  [29.25, "hit3", null, 751, 196, 1.83],
  [30, "secret", null, 556, 312, 2.03],
  [31.5, "discover", null, 584, 345, 2.12],
  [33, "hit0", null, 640, 360, 1],
  [34, "clean", null, 640, 360, 1],
  [37, "stats", null, 580, 380, 1],
  [38, "stats", null, 696, 354, 1.278],
  [39.9, "matrix", null, 724, 388, 1.31],
  [41.25, "stats", null, 662, 295, 1.24],
  [42, "recordings", [567, 44], 685, 283, 1.27],
  [43.5, "matches", [435, 44], 706, 276, 1.29],
  [44.5, "matches", null, 901, 244, 2.2],
  [46, "replay", [881, 249], 580, 380, 1],
  [46.55, "replay", null, 833, 423, 1.69],
  [47.5, "jump", [1016, 464], 567, 367, 1.12],
  [50, "news", null, 580, 380, 1],
  [51, "news0", [379, 31], 628, 225, 1.57],
  [52, "news1", [457, 31], 587, 191, 1.61],
  [53, "search", [737, 31], 583, 187, 1.61],
  [54, "account", null, 580, 380, 1],
  [55.1, "account2", null, 559, 375, 1.93],
  [56.8, "account2", null, 554, 388, 1.99],
  [60, "settings", null, 580, 380, 1],
  [60.6, "rec", null, 707, 380, 1.33],
  [61.5, "hevc", [910, 506], 863, 457, 1.72],
  [62.47, "size", null, 694, 376, 1.36],
  [63.33, "large", [483, 318], 537, 323, 1.78],
  [64, "end"],
];
// Short supers live beside the UI, never on top of its controls.
const supers = [
  [4, "01", "初见", "炉石传说", "记牌器", "HSBuddy  ·  Windows"],
  [7, "01", "外观", "浅色深色", "一键切换", "也可跟随系统"],
  [10, "02", "卡组库", "你的卡组", "井然有序", "查看曲线，复制卡组代码"],
  [14, "03", "实时浮窗", "进入对局", "自动就位", "我方牌库与对手手牌"],
  [18, "03", "实时记牌", "下一抽", "几率多大？", "以牌库中仅剩一张为例"],
  [21, "03", "墓地", "打过的牌", "随时查", "随从、法术、弃牌与爆牌"],
  [23, "03", "手牌溯源", "对手的牌", "从哪来？", "M 起手    G 衍生    B 回手"],
  [27, "03", "动态场攻", "每次攻击", "实时更新", "跟踪本回合剩余场攻"],
  [30, "03", "奥秘与发现", "排除奥秘", "预览卡池", "查看候选牌与命中率估算"],
  [33, "04", "纯净录屏", "留下精彩", "隐藏浮窗", "开启录屏后只录游戏画面"],
  [37, "05", "战绩统计", "先手后手", "哪边更稳？", "对比胜率与每日趋势"],
  [39.8, "05", "战绩统计", "对阵谁", "最拿手？", "按职业查看胜负场次"],
  [42, "05", "录像管理", "选中一局", "随时回看", "从对局记录直接打开录像"],
  [46, "05", "回合时间轴", "回到关键的", "那一回合", "点击节点，跳转回放"],
  [50, "06", "最新资讯", "三个频道", "一处浏览", "按关键词查找文章"],
  [54, "07", "战网账号", "两个账号", "轻松管理", "以战网实际验证要求为准"],
  [60, "08", "系统设置", "录屏与浮窗", "由你设置", "画质、编码、尺寸与透明度"],
  [64],
];
function label(t) {
  const i = supers.findLastIndex((a) => a[0] <= t),
    [at, num, section, a, b, sub] = supers[i],
    p = ease((t - at) / 0.38);
  group(
    () => {
      text(num + "   /   " + section, 0, 0, 26, blue, 600);
      box(0, 51, 54, 5, 2, blue);
      text(a, 0, 143, 60, white, 700);
      text(b, 0, 230, 60, white, 700);
      text(sub, 0, 338, 26, gray);
    },
    76 - 30 * (1 - p),
    342,
    1,
    p * ease((supers[i + 1][0] - t) / 0.2),
  );
  const stamp = (at, to, a, b, color = blue) => {
    if (t < at || t >= to) return;
    const progress = ease((t - at) / 0.24);
    group(
      () => {
        box(0, 0, 329, 100, 19, "#0c1b31", color + "66", 1.8);
        text(a, 20, 49, 24, white, 500);
        text(b, 307, 47, 41, color, 700, "right");
      },
      76,
      755 + 16 * (1 - progress),
      1,
      progress * ease((to - t) / 0.16),
    );
  };
  stamp(18, 19.5, "剩余 20 张", "5.0%");
  stamp(19.5, 21, "剩余 19 张", "5.3%");
  ["10", "6", "3", "0"].forEach((v, i) =>
    stamp(27 + i * 0.75, 27.75 + i * 0.75, "敌方场攻", v, "#ff96ac"),
  );
  const hint = (from, to, lines) => {
    if (t < from || t >= to) return;
    const a = ease((t - from) / 0.25) * ease((to - t) / 0.18);
    group(() => {
      const h = 38 + lines.length * 42;
      box(0, 0, 357, h, 17, "#0e2038", "#74baff60", 1.5);
      box(0, 20, 4, h - 40, 2, blue);
      lines.forEach((line, i) => text(line, 18, 38 + 42 * i, 26, i ? white : blue, 600));
    }, 76, 741 + 10 * (1 - a), 1, a);
  };
  const cost = ["录屏会额外占用", "GPU 资源和硬盘空间。"];
  hint(33, 37, cost);
  hint(42, 46, cost);
  hint(54, 60, ["战网登录状态有效时，", "切号通常无需再次输入", "手机验证码。"]);
  stamp(47.5, 49.96, "跳转至", "第 8 回合");
}
function logoIntro(t) {
  const move = ease((t - 3.43) / 1.18),
    fold = ease((t - 0.45) / 1.45);
  const x = mix(960, 523, move),
    y = mix(426, 133, move);
  halo(x, y, 570, "#2485ff37");
  group(
    () => {
      for (let i of [1, -1]) {
        card(
          i * mix(430, 10, fold),
          120 * (1 - fold) * i,
          mix(535, 134, fold),
          i * mix(0.52, 0.08, fold),
          0,
          (1 - fold) * 3.25,
        );
      }
    },
    x,
    y,
    1,
    ease(t / 0.55) * (1 - ease((t - 1.62) / 0.4)),
  );
  group(
    () => brand(0, 0, 200),
    x,
    y,
    (1 - 0.74 * move) * (0.84 + 0.16 * ease((t - 1.6) / 0.5)),
    ease((t - 1.54) / 0.44),
  );
  group(
    () => {
      text("HSBuddy", 0, 0, 116, white, 700, "center");
      text("炉石传说轻量化记牌器", 0, 120, 36, blue, 500, "center");
    },
    960,
    634 + 32 * (1 - ease((t - 1.78) / 0.69)),
    1,
    ease((t - 1.78) / 0.65) * (1 - ease((t - 3.36) / 0.54)),
  );
}
function show(t) {
  const i = actions.findLastIndex((a) => a[0] <= t),
    [at, key, , cx, cy, z] = actions[i];
  const playing = t >= 14 && t < 37,
    iw = playing ? 1280 : 1160,
    ih = playing ? 720 : 760;
  const start = ease((t - 4) / 0.75),
    closing = ease((t - 63.52) / 0.53);
  const w = 1376,
    h = (w * ih) / iw,
    x = 1158,
    y = 540;
  const prev = actions[i - 1] || actions[i];
  const change = cuts.includes(at);
  const p = change ? 1 : ease((t - at) / Math.min(0.72, (actions[i + 1][0] - at) * 0.78));
  const zoom = mix(prev[5], z, p) + 0.012 * ease((t - at) / 1.6),
    scale = (zoom * w) / iw;
  const sx = Math.min(0, Math.max(w - iw * scale, w / 2 - mix(prev[3], cx, p) * scale));
  const sy = Math.min(0, Math.max(h - ih * scale, h / 2 - mix(prev[4], cy, p) * scale));
  const content = (k, opacity) =>
    group(
      () => {
        if (playing) {
          if (k !== "clean") c.drawImage(pics[k], 0, 0, iw, ih);
        } else {
          c.drawImage(pics[k], 0, 0, iw, ih);
          if (k === "jump" || k === "replay")
            group(() => arena(t, k === "jump" ? 48.3 : 52), 26, 130, 852 / 1280);
        }
      },
      0,
      0,
      1,
      opacity,
    );
  const fade = change ? ease((t - at) / 0.32) : 1;
  group(
    () => {
      c.translate(-w / 2, -h / 2);
      box(-2, 12, w + 4, h + 10, 26, "#01040a80");
      box(0, 0, w, h, 24, "#07090e");
      c.save();
      c.clip();
      group(
        () => {
          if (playing) arena(t, t >= 33 ? 35.3 : 27.75);
          const blend = ease(
            (t - at) / (at === 34 ? 0.67 : at === 8 ? 0.5 : at === 39.9 ? 0.26 : 0.125),
          );
          if (blend < 1 && !change && prev[1] !== key) {
            content(prev[1], playing ? 1 - blend : 1);
            content(key, blend);
          } else content(key, 1);
          if (t >= 19.38 && t < 19.96) {
            const u = sat((t - 19.38) / 0.58);
            card(933 - 204 * u, 460 + 175 * u, 114 + 0.001 * u, -0.23 + u * 0.55, 0, Math.PI * u);
          }
          const mark = (from, to, xx, yy, ww, hh) => {
            if (t < from || t > to) return;
            const v = ease((t - from) / 0.28) * ease((to - t) / 0.26);
            group(() => box(xx, yy, ww, hh, 7, "#66bbff12", "#68caff", 3 / scale), 0, 0, 1, v);
          };
          mark(10.37, 11.42, 273, 187, 337, 69);
          mark(18.66, 20.44, 1009, 664, 228, 22);
          mark(23.73, 26.69, 26, 86, 224, 46);
          mark(27.33, 29.95, 868, 154, 98, 49);
          mark(38.25, 39.82, 703, 251, 430, 96);
          mark(55.88, 57.95, 565, 328, 261, 175);
        },
        sx,
        sy,
        scale,
      );
      c.restore();
      box(0, 0, w, h, 24, null, "#afccff66", 1.65);
      const clicks = actions.filter((a) => a[2] && a[0] > t - 0.47 && a[0] < t + 0.86);
      for (const [when, , [tx, ty]] of clicks) {
        const dt = t - when,
          enter = ease((dt + 0.86) / 0.77);
        const px = sx + tx * scale + (1 - enter) * 105,
          py = sy + ty * scale + (1 - enter) * 93;
        if (px > 0 && px < w && py > 0 && py < h)
          group(() => pointer(px, py, dt), 0, 0, 1, ease((dt + 0.86) / 0.23) * ease((0.47 - dt) / 0.26));
      }
    },
    x + 45 * (1 - fade),
    y + 48 * (1 - start),
    (0.86 + 0.14 * start) * (1 - 0.09 * closing),
    start * fade * (1 - closing),
  );
  label(t);
  group(
    () => {
      brand(0, 0, 50);
      text("HSBuddy", 40, -2, 33, white, 700);
    },
    103,
    134,
    1,
    ease((t - 4.35) / 0.36),
  );
  text("功能演示  ·  模拟数据", 76, 959, 22, gray);
  box(76, 1007, 300, 3, 1, "#253451");
  box(76, 1007, (300 * (t - 4)) / 60, 3, 1, blue);
}
function end(t) {
  if (t < 66.5) {
    const p = ease((t - 63.9) / 0.66),
      q = ease((t - 65.32) / 1.04);
    for (const [i, k] of ["stats", "recordings", "deck"].entries()) {
      const d = [-1, 1, 0][i];
      windowShot(
        pics[k],
        960 + d * 610 * p * (1 - q),
        547 + (1 - p) * 420 - 88 * d,
        (i === 2 ? 1000 : 800) * (1 - 0.88 * q),
        p * (1 - q),
        d * 0.12 * (1 - q),
      );
    }
  }
  if (t < 66) return;
  const p = ease((t - 66) / 0.52),
    q = ease((t - 68.36) / 0.68);
  group(
    () => {
      brand(0, 0, 158);
      text("HSBuddy", 0, 208, 100, white, 700, "center");
      text(
        "官方日志解析     /     不读取游戏内存     /     不注入游戏进程",
        0,
        355,
        36,
        blue,
        500,
        "center",
      );
    },
    960,
    344 - 60 * q,
    0.86 + 0.14 * p,
    p * (1 - q),
  );
  if (t >= 68.5)
    group(
      () => {
        halo(960, 340, 570, "#176eff35");
        brand(960, 166, 120);
        text("HSBuddy", 960, 321, 94, white, 700, "center");
        text("记牌交给我，专注每一步。", 960, 449, 46, white, 600, "center");
        box(388, 558, 1144, 344, 28, "#0c1627f0", "#88b9ff55", 2);
        code(442, 607, 6);
        text("Windows 版下载", 748, 647, 42, white, 700);
        text("扫码前往 GitHub Releases", 748, 715, 28, blue);
        text("github.com/Pikaconan/HSBuddy/releases", 748, 790, 27, gray);
        box(1170, 614, 2, 141, 1, "#3a4961");
        text("QQ 交流群", 1224, 650, 30, gray, 500);
        text("1128868170", 1224, 715, 43, white, 700);
        text("HSBuddy 仍处于开发测试阶段，局内计数器等功能正在持续完善中。", 960, 982, 35, white, 500, "center");
      },
      0,
      26 * (1 - q),
      1,
      ease((t - 68.6) / 0.53),
    );
}
function frame(t) {
  background(t);
  if (t < 4.62) logoIntro(t);
  if (t >= 4 && t < 64) show(t);
  if (t >= 63.9) end(t);
  // Overlap outgoing and incoming chapters so there is no empty transition frame.
  const cut = cuts.find((s) => t >= s && t < s + 0.32);
  if (cut) group(() => c.drawImage(tails.get(cut), 0, 0), 0, 0, 1, 1 - ease((t - cut) / 0.32));
}
const cuts = [14, 37, 50, 54, 60];
const tails = new Map();
for (const t of cuts) {
  frame(t - 1 / 60);
  tails.set(
    t,
    stage(W, H, () => c.drawImage(canvas, 0, 0)),
  );
}
function artwork() {
  background(11);
  halo(1360, 600, 650, "#207fff50");
  windowShot(pics.stats, 1390, 415, 1070, 1, 0.08);
  windowShot(pics.deck, 1270, 605, 1140, 1, -0.048);
  card(1683, 805, 375, 0.19, 0, 0.23);
  brand(140, 140, 96);
  text("HSBuddy", 218, 135, 68, white, 700);
  text("炉石传说", 88, 390, 121, white, 700);
  text("记牌器", 81, 563, 156, grad(86, 475, 592, 662, "#bef5ff", "#4ca5ff"), 700);
  text("从实时记牌，到逐回合复盘", 95, 757, 42, white, 600);
  box(96, 857, 64, 6, 2, blue);
  text("76 秒产品导览     /     Windows", 96, 927, 31, gray);
  fs.writeFileSync("out/HSBuddy-Cover.png", canvas.toBuffer("image/png"));
  const poster = stage(1440, 1920, () => {
    c.drawImage(canvas, 0, 0, 1920, 1080, 0, 0, 1440, 810);
    c.fillStyle = grad(0, 780, 0, 1920, "#091732", "#030711");
    c.fillRect(0, 780, 1440, 1140);
    c.fillStyle = grad(0, 630, 0, 782, "#09173200", "#091732");
    c.fillRect(0, 630, 1440, 152);
    text("记牌交给我，专注每一步。", 720, 809, 65, white, 700, "center");
    for (const [i, [key, a, b]] of [
      ["deck", "卡组随手查", "查看费用曲线与套牌详情"],
      ["stats", "战绩有记录", "对比先后手与对阵胜率"],
      ["jump", "复盘有重点", "按回合跳转纯净录像"],
    ].entries()) {
      const x = 278 + i * 442;
      windowShot(pics[key], x, 1112, 408);
      if (i === 2) group(() => arena(45.6), x - 195, 1024, 0.234);
      text(a, x, 1318, 40, white, 700, "center");
      text(b, x, 1386, 29, gray, 500, "center");
    }
    box(88, 1498, 1264, 2, 0, "#3a4e6b");
    code(113, 1570, 6);
    text("HSBuddy", 418, 1618, 62, white, 700);
    text("扫码下载 Windows 版", 418, 1722, 35, blue);
    text("github.com/Pikaconan/HSBuddy/releases", 418, 1793, 28, gray);
    text("QQ 交流群", 1037, 1628, 34, gray);
    text("1128868170", 1037, 1717, 48, white, 700);
    text("功能演示  ·  模拟数据       /       HSBuddy 仍处于开发测试阶段，局内计数器等功能正在持续完善中。", 102, 1870, 24, gray);
  });
  fs.writeFileSync("out/HSBuddy-Poster.png", poster.toBuffer("image/png"));
}
if (mode === "preview") {
  artwork();
  for (const t of [1, 3, 5, 9, 12, 13, 15, 19, 22, 25, 28, 31, 34, 36, 39, 41, 43, 45, 48, 51, 55, 57, 59, 61, 63, 65, 67, 70, 75]) {
    frame(t);
    fs.writeFileSync("cache/f" + t + ".jpg", canvas.toBuffer("image/jpeg", 93));
  }
} else {
  const test = mode === "test",
    frames = test ? 180 : 4560;
  const encoder = spawn(
    "node_modules/@ffmpeg-installer/win32-x64/ffmpeg.exe",
    [
      "-y",
      "-loglevel",
      "error",
      "-f",
      "rawvideo",
      "-vcodec",
      "rawvideo",
      "-pix_fmt",
      "rgba",
      "-s",
      "1920x1080",
      "-r",
      "60",
      "-i",
      "pipe:0",
      "-f",
      "s16le",
      "-ar",
      "48000",
      "-ac",
      "2",
      "-i",
      "cache/score.pcm",
      "-c:v",
      "libx264",
      "-crf",
      "16",
      "-preset",
      "veryfast",
      "-pix_fmt",
      "yuv420p",
      "-colorspace",
      "bt709",
      "-color_trc",
      "bt709",
      "-color_primaries",
      "bt709",
      "-vf",
      "scale=out_color_matrix=bt709",
      "-c:a",
      "aac",
      "-b:a",
      "256k",
      "-shortest",
      "-movflags",
      "+faststart",
      test ? "cache/test.mp4" : "out/HSBuddy-Promo.mp4",
    ],
    { stdio: ["pipe", "ignore", "inherit"] },
  );
  const finish = once(encoder, "close"),
    begin = Date.now();
  for (let i = 0; i < frames; i++) {
    frame(i / 60 + (test ? 32 : 0));
    if (!encoder.stdin.write(canvas.data())) await once(encoder.stdin, "drain");
    if (i % 600 === 0) console.log(i, "frames", Math.round((Date.now() - begin) / 1000), "s");
  }
  encoder.stdin.end();
  if ((await finish)[0]) throw Error("Encode failed");
  console.log("Encoded", frames, "frames in", (Date.now() - begin) / 1000);
}
