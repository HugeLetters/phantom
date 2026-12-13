import { WORK, OUT, render } from "./lib";
import { readdirSync, writeFileSync } from "node:fs";
import * as path from "node:path";

// Pairs sheet (iter/overview-pairs.png), used in round 11 to choose pairs: candidate light/dark pairs, each row showing the light icon on a light
// panel and the dark icon on a dark panel (as the Dock would in each Appearance), at 256 px plus
// 64 and 32 px renders at 2x (nearest neighbour).

// Icons by design number, from the round folders (round 5 on, so numbers are unique)
const ROOT = path.join(WORK, "..");
const SRC: Record<string, string> = {};
for (const d of readdirSync(ROOT)) {
  if (!/^round\d+$/.test(d)) continue;
  for (const x of readdirSync(path.join(ROOT, d))) {
    if (x.endsWith(".svg") && parseInt(d.slice(5), 10) >= 5) {
      SRC[x.split("-")[0]] = path.join(ROOT, d, x.slice(0, -4));
    }
  }
}
// (label, light, dark)
const PAIRS: [string, string, string][] = [
  ["46 + 82  (chosen)", "46", "82"],
  ["46 + 86  stars on black, deep-red burst", "46", "86"],
  ["46 + 87  stars on black, mid-red burst", "46", "87"],
  ["46 + 88  ember stars, mid-red burst", "46", "88"],
];
const LIGHT_BG = "#e8e8ea", DARK_BG = "#1c1c1e";
const ROW = 400, PANEL = 640, BIG = 256;

const names = new Set<string>();
for (const [, l, d] of PAIRS) {
  names.add(l);
  names.add(d);
}
for (const name of names) {
  for (const size of [BIG, 64, 32]) {
    render(SRC[name] + ".svg", path.join(OUT, `pair-${name}-${size}.png`), String(size));
  }
}

const w = 2 * PANEL + 40, h = PAIRS.length * ROW;
let s = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${w}" height="${h}">` +
  `<rect width="${w}" height="${h}" fill="#8e8f93"/>`;
PAIRS.forEach(([label, light, dark], i) => {
  const y = i * ROW;
  s += `<text x="20" y="${y + 50}" font-family="Helvetica Neue, Arial" font-weight="bold" ` +
    `font-size="40" fill="#111">${label}</text>`;
  const items: [string, string, string][] = [[light, LIGHT_BG, "light"], [dark, DARK_BG, "dark"]];
  items.forEach(([name, bg, tag], j) => {
    const x = 20 + j * PANEL;
    const fg = j === 0 ? "#111" : "#eee";
    s += `<rect x="${x}" y="${y + 70}" width="${PANEL - 20}" height="${ROW - 90}" rx="20" fill="${bg}"/>`;
    s += `<image x="${x + 20}" y="${y + 90}" width="${BIG}" height="${BIG}" xlink:href="pair-${name}-${BIG}.png"/>`;
    s += `<image x="${x + 300}" y="${y + 110}" width="128" height="128" image-rendering="optimizeSpeed" xlink:href="pair-${name}-64.png"/>`;
    s += `<image x="${x + 460}" y="${y + 142}" width="64" height="64" image-rendering="optimizeSpeed" xlink:href="pair-${name}-32.png"/>`;
    s += `<text x="${x + 300}" y="${y + 300}" font-family="Helvetica Neue, Arial" font-size="32" ` +
      `fill="${fg}">${tag}: ${name}</text>`;
  });
});
s += "</svg>";
const p = path.join(OUT, "overview-pairs.svg");
writeFileSync(p, s);
render(p, path.join(OUT, "overview-pairs.png"), String(w));