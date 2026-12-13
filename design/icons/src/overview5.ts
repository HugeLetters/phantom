import { mod, OUT, render } from "./lib";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

// Round 5 contact sheets. Each family starts a new row; the earlier versions it builds on come first,
// labelled "was NNx" in grey, then the new designs. Main preview 390 px, 64 and 32 px renders at 2x
// (nearest neighbour), number 60 px, name 48 px.

const SHEETS: Record<string, [string[], string[]][]> = {
  red: [
    [["01f-flat-mask", "01h-star-pattern", "01i-dark-stars", "01j-rings-splatter", "01k-ink-splatter", "01g-blindfold-mask"],
     ["r5-01-flat-mask", "r5-02-stars", "r5-03-rings", "r5-04-stars-black", "r5-05-splatter", "r5-06-splatter-big",
      "r5-07-flame-mask", "r5-08-flame-inlay"]],
    [["02d-card-big-ghost", "02e-card-star-print"], ["r5-09-card", "r5-10-card-stars"]],
    [["04g-download-ghost-shaded"], ["r5-11-grin", "r5-12-chevrons", "r5-13-halftone"]],
    [["08g-bighead-centred", "08h-bighead-small-burst", "08i-bighead-white-burst"],
     ["r5-14-keyhole", "r5-15-keyhole-white", "r5-16-white-burst"]],
  ],
  p3: [
    [["07i-shadow-mask-white", "07j-shadow-dark-underwater", "07k-shadow-white-underwater", "07l-shadow-dark-hour"],
     ["r5-17-ghost-sky", "r5-18-ghost-water", "r5-19-ghost-flame", "r5-20-shadow-flame", "r5-21-shadow-white",
      "r5-22-shadow-sky", "r5-23-hour-shadow", "r5-24-hour-ghost"]],
  ],
};
const COLS = 6, CW = 480, CH = 700, TILE = 390;

type Tile = [string, string, string, boolean] | null;

for (const [sheet, families] of Object.entries(SHEETS)) {
  const tiles: Tile[] = []; // (name, label_num, label_name, previous?) with null marking a forced row break
  for (const [prev, nw] of families) {
    if (tiles.length) {
      const k = mod(-tiles.length, COLS);
      for (let j = 0; j < k; j++) tiles.push(null);
    }
    for (const n of prev) tiles.push([n, "was " + n.split("-")[0], "", true]);
    for (const n of nw) tiles.push([n, n.split("-")[1], n.split("-").slice(2).join("-"), false]);
  }
  const rows = Math.ceil(tiles.length / COLS);
  const w = COLS * CW, h = rows * CH;
  let s = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${w}" height="${h}">` +
    `<rect width="${w}" height="${h}" fill="#8e8f93"/>`;
  tiles.forEach((t, i) => {
    if (t === null) return;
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
  });
  s += "</svg>";
  const p = join(OUT, `overview-round5-${sheet}.svg`);
  writeFileSync(p, s);
  render(p, join(OUT, `overview-round5-${sheet}.png`), String(w));
}