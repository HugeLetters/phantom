import { OUT, render, mod } from "./lib";
import { writeFileSync } from "node:fs";
import * as path from "node:path";

// Round 7 contact sheets (same layout as overview5.ts). Each family starts a new row; the earlier versions it builds on come first,
// labelled "was NNx" in grey, then the new designs. Main preview 390 px, 64 and 32 px renders at 2x
// (nearest neighbour), number 60 px, name 48 px.

const SHEETS: Record<string, [string[], string[]][]> = {
  red: [
    [["r5-02-stars", "r6-25-tri-mask-stars"], ["r7-46-mid-mask-stars", "r7-47-mid-mask-rings"]],
    [["r6-28-flame-eyes-stars"], ["r7-48-flame-eyes-out", "r7-49-flame-eyes-red"]],
    [["r5-09-card", "r5-10-card-stars", "r6-30-card-tri-mask"], ["r7-50-card-mid-mask", "r7-51-card-mid-mask-stars"]],
    [["r6-33-keyhole-white", "r6-34-keyhole-black"], ["r7-52-keyhole-big-eyes", "r7-53-keyhole-mask-white", "r7-54-keyhole-mask-black"]],
  ],
  p3: [
    [["r5-21-shadow-white", "r6-36-hour-shadow", "r6-37-blue-moon-shadow", "r6-40-keyart-shadow"],
     ["r7-55-shadow-dark-water", "r7-56-shadow-white-keyart", "r7-57-dark-water-wedge", "r7-58-white-water-wedge"]],
  ],
};
const COLS = 6, CW = 480, CH = 700, TILE = 390;

type Tile = [string, string, string, boolean] | null;

for (const [sheet, families] of Object.entries(SHEETS)) {
  const tiles: Tile[] = [];  // (name, label_num, label_name, previous?) with null marking a forced row break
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
  const p = path.join(OUT, `overview-round7-${sheet}.svg`);
  writeFileSync(p, s);
  render(p, path.join(OUT, `overview-round7-${sheet}.png`), w);
}