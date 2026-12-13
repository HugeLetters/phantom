import { OUT, RENDER, render } from "./lib";
import { ICONS, PAIRS, ICONS_DIR } from "./app_icons";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

// Picks sheet (../overview-picks.png): every pick with its number and name (main preview plus 64 and
// 32 px at 2x), grouped by theme, then each designed pair with the dark icon on a dark panel and the
// light one on a light panel. Icons, pairs and names come from app_icons.py.

const SRC: Record<string, string> = {};
const NAMES: Record<string, string> = {};
const NUMS: Record<string, string> = {};
for (const [id_, name, _t, num] of ICONS as any[]) {
  SRC[id_] = join(ICONS_DIR, "picks", id_);
  NAMES[id_] = name;
  NUMS[id_] = String(num);
}
const ICON_ROWS: string[][] = ["plain", "persona-3-reload"].map((theme) =>
  (ICONS as any[]).filter(([_i, _n, t, _num]) => t === theme).map(([i]) => i as string)
);
const P5: string[] = (ICONS as any[]).filter(([_i, _n, t, _num]) => t === "persona-5").map(([i]) => i as string);
ICON_ROWS.push(P5.slice(0, 3));
ICON_ROWS.push(P5.slice(3));
const LIGHT_BG = "#e8e8ea", DARK_BG = "#1c1c1e", TILE = 256, CW = 340, CH = 470;
const FONT = 'font-family="Helvetica Neue, Arial"';

for (const n of Object.keys(SRC)) {
  for (const size of [TILE, 64, 32]) {
    render(SRC[n] + ".svg", join(OUT, `final-${n}-${size}.png`), String(size));
  }
}

function tile(x: number, y: number, n: string, fg: string = "#111"): string {
  return (`<image x="${x}" y="${y}" width="${TILE}" height="${TILE}" xlink:href="final-${n}-${TILE}.png"/>` +
    `<image x="${x + 20}" y="${y + 270}" width="128" height="128" image-rendering="optimizeSpeed" xlink:href="final-${n}-64.png"/>` +
    `<image x="${x + 180}" y="${y + 302}" width="64" height="64" image-rendering="optimizeSpeed" xlink:href="final-${n}-32.png"/>` +
    `<text x="${x + Math.floor(TILE / 2)}" y="${y + 440}" text-anchor="middle" ${FONT} font-size="22" fill="${fg}">` +
    `<tspan font-weight="bold">${NUMS[n]}</tspan> ${NAMES[n]}</text>`);
}

const cols = Math.max(...ICON_ROWS.map((r) => r.length));
let w = Math.max(cols * CW, 2 * (CW + 40)) + 40;
let y = 20;
let s = "";
s += `<text x="20" y="${y + 40}" ${FONT} font-weight="bold" font-size="44" fill="#111">Icons</text>`;
y += 70;
for (const row of ICON_ROWS) {
  row.forEach((n, i) => {
    s += tile(20 + i * CW + Math.floor((CW - TILE) / 2), y, n);
  });
  y += CH;
}
s += `<text x="20" y="${y + 40}" ${FONT} font-weight="bold" font-size="44" fill="#111">Pairs (dark / light)</text>`;
y += 70;
const PW = 2 * CW + 40;
(PAIRS as any[]).forEach(([dark, light]: [string, string], i: number) => {
  const x = 20 + (i % 2) * (PW + 40);
  if (i % 2 === 0 && i) {
    y += CH + 80;
  }
  s += (`<text x="${x}" y="${y + 34}" ${FONT} font-weight="bold" font-size="30" fill="#111">` +
    `${NAMES[dark]} / ${NAMES[light]}</text>`);
  s += `<rect x="${x}" y="${y + 50}" width="${CW}" height="${CH + 10}" rx="20" fill="${DARK_BG}"/>`;
  s += `<rect x="${x + CW}" y="${y + 50}" width="${CW}" height="${CH + 10}" rx="20" fill="${LIGHT_BG}"/>`;
  s += tile(x + Math.floor((CW - TILE) / 2), y + 60, dark, "#eee") + tile(x + CW + Math.floor((CW - TILE) / 2), y + 60, light);
});
y += CH + 90;
w = Math.max(w, 2 * (PW + 40) + 20);
s = (`<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${w}" height="${y}">` +
  `<rect width="${w}" height="${y}" fill="#8e8f93"/>` + s + "</svg>");
const p = join(OUT, "overview-picks.svg");
writeFileSync(p, s);
render(p, join(ICONS_DIR, "overview-picks.png"), String(w));