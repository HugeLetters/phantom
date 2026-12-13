import { OUT, RENDER, render } from "./lib";
import { writeFileSync } from "node:fs";
import * as path from "node:path";

// Round 10 contact sheet (same layout as overview5.ts, without "was" panels)

const names = ["r10-65-neutral-flat", "r10-66-neutral-lit", "r10-67-neutral-outline", "r10-68-neutral-round-eyes", "r10-69-neutral-soft", "r10-70-neutral-soft-oval", "r10-71-neutral-soft-shallow", "r10-72-neutral-soft-flatter", "r10-73-neutral-soft-mid", "r10-74-neutral-soft-35", "r10-75-neutral-wave", "r10-76-neutral-even", "r10-77-neutral-even-round"];
const CW = 480, CH = 700, TILE = 390;
const w = names.length * CW, h = CH;
let s = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${w}" height="${h}">` +
  `<rect width="${w}" height="${h}" fill="#8e8f93"/>`;
names.forEach((n, i) => {
  const x = i * CW + Math.floor((CW - TILE) / 2), y = 20;
  s += `<image x="${x}" y="${y}" width="${TILE}" height="${TILE}" xlink:href="${n}.png"/>`;
  s += `<image x="${x + 50}" y="${y + 400}" width="128" height="128" image-rendering="optimizeSpeed" xlink:href="${n}-64.png"/>`;
  s += `<image x="${x + 230}" y="${y + 432}" width="64" height="64" image-rendering="optimizeSpeed" xlink:href="${n}-32.png"/>`;
  const num = n.split("-")[1];
  const name = n.split("-").slice(2).join("-");
  s += `<text x="${x + Math.floor(TILE / 2)}" y="${y + 596}" text-anchor="middle" font-family="Helvetica Neue, Arial" ` +
    `font-weight="bold" font-size="60" fill="#111">${num}</text>` +
    `<text x="${x + Math.floor(TILE / 2)}" y="${y + 648}" text-anchor="middle" font-family="Helvetica Neue, Arial" ` +
    `font-size="48" fill="#111">${name}</text>`;
});
s += "</svg>";
const p = path.join(OUT, "overview-round10.svg");
writeFileSync(p, s);
render(p, path.join(OUT, "overview-round10.png"), String(w));