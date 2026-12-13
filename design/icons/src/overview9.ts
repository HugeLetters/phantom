import { OUT, render } from "./lib";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

// Round 9 contact sheet (same layout as overview5.ts). Each family starts a new row; the earlier versions it builds on come first,
// labelled "was NNx" in grey, then the new designs. Main preview 390 px, 64 and 32 px renders at 2x
// (nearest neighbour), number 60 px, name 48 px.

const SHEETS: Record<string, [string[], string[]][]> = {
  all: [[["r7-53-keyhole-mask-white", "r8-61-keyhole-mask-eyes"], ["r9-63-keyhole-bigger-eyes", "r9-64-keyhole-bigger-eyes-black"]]],
};
const [COLS, CW, CH, TILE] = [6, 480, 700, 390];

type Tile = [string, string, string, boolean] | null;

for (const [sheet, families] of Object.entries(SHEETS)) {
  const tiles: Tile[] = []; // (name, label_num, label_name, previous?) with null marking a forced row break
  for (const [prev, nw] of families) {
    if (tiles.length) {
      const k = mod(-tiles.length, COLS);
      for (let j = 0; j < k; j++) tiles.push(null);
    }
    for (const n of prev) tiles.push([n, "was " + n.split("-")[1], "", true]);
    for (const n of nw) tiles.push([n, n.split("-")[1], n.split("-").slice(2).join("-"), false]);
  }
  const rows = Math.ceil(tiles.length / COLS);
  const w = COLS * CW, h = rows * CH;
  let s = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${w}" height="${h}">` +
    `<rect width="${w}" height="${h}" fill="#8e8f93"/>`;
  for (let i = 0; i < tiles.length; i++) {
    const t = tiles[i];
    if (t === null) continue;
    const [n, num, name, prev] = t;
    const x = (i % COLS) * CW + Math.floor((CW - TILE) / 2);
    const y = Math.floor(i / COLS) * CH + 20;
    if (prev) {
      s += `<rect x="${x - 12}" y="${y - 12}" width="${TILE + 24}" height="${CH - 16}" rx="18" fill="#7a7b80"/>`;
    }
    s += `<image x="${x}" y="${y}" width="${TILE}" height="${TILE}" xlink:href="${n}.png"/>`;
    s += `<image x="${x + 50}" y="${y + 400}" width="128" height="128" image-rendering="optimizeSpeed" xlink:href="${n}-64.png"/>`;
    s += `<image x="${x + 230}" y="${y + 432}" width="64" height="64" image-rendering="optimizeSpeed" xlink:href="${n}-32.png"/>`;
    const col = prev ? "#3a3a3a" : "#111";
    s += `<text x="${x + Math.floor(TILE / 2)}" y="${y + 596}" text-anchor="middle" font-family="Helvetica Neue, Arial" ` +
      `font-weight="bold" font-size="60" fill="${col}">${num}</text>`;
    if (name) {
      s += `<text x="${x + Math.floor(TILE / 2)}" y="${y + 648}" text-anchor="middle" font-family="Helvetica Neue, Arial" ` +
        `font-size="48" fill="#111">${name}</text>`;
    }
  }
  s += "</svg>";
  const p = join(OUT, `overview-round9-${sheet}.svg`);
  writeFileSync(p, s);
  render(p, join(OUT, `overview-round9-${sheet}.png`), w);
}