import fs from "node:fs";
import {
  background, blue, box, brand, card, grad, gray, group, halo, pics, stage, text, white, windowShot,
} from "./graphics.mjs";

const cover = stage(1600, 1200, () => {
  group(() => background(11), -300, 0, 1200 / 1080);
  halo(1220, 520, 745, "#1f86ff80");
  windowShot(pics.stats, 1198, 465, 935, 1, 0.105);
  windowShot(pics.deck, 1084, 722, 934, 1, -0.066);
  halo(1355, 913, 317, "#387aff47");
  card(1344, 907, 394, 0.19, 0, 0.23);

  brand(126, 142, 94);
  text("HSBuddy", 204, 138, 68, white, 700);
  text("炉石传说", 67, 406, 125, white, 700);
  text("记牌器", 62, 590, 163, grad(69, 500, 558, 681, "#bef5ff", "#4ca5ff"), 700);
  text("从实时记牌，到逐回合复盘", 77, 782, 40, white, 600);
  box(80, 976, 68, 6, 3, blue);
  text("76 秒产品导览     /     Windows", 80, 1046, 31, gray);
});
fs.mkdirSync("out", { recursive: true });
fs.writeFileSync("out/HSBuddy-Cover-4x3.png", cover.toBuffer("image/png"));
