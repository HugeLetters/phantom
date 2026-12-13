import { OUT, RENDER, render } from "./lib";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

// contact sheet per round: each concept at 300px with real-size 64 and 32 px renders beneath, numbered.
// usage: bun overview.ts 2|3

// Python's round(): banker's rounding on exact halves
function pyRound(x: number): number {
  const fl = Math.floor(x);
  const diff = x - fl;
  if (diff < 0.5) return fl;
  if (diff > 0.5) return fl + 1;
  return fl % 2 === 0 ? fl : fl + 1;
}

const ROUNDS: Record<number, string[]> = {
  2: ["01b-masked-ghost-angular", "01b-masked-ghost-angular-small", "02b-calling-card-ghost",
      "04b-download-ghost-red", "04c-download-ghost-black", "07d-masked-ghost-p3", "07e-sinking-ghost",
      "08b-keyhole-ghost-bighead", "08c-keyhole-ghost-tall", "08d-keyhole-ghost-bell"],
  3: ["01c-masked-ghost-simple-glasses", "01d-masked-ghost-medium-dots", "01e-masked-ghost-big-dots",
      "02c-red-card-white-ghost", "04d-download-ghost-burst", "04e-download-ghost-plain",
      "07f-p3-gradient-wedge", "07g-p3-moon-window", "07h-p3-underwater",
      "08e-bighead-wide-neck", "08f-bighead-wide-neck-burst"],
  4: ["01f-flat-mask", "01g-blindfold-mask", "01h-star-pattern", "01i-dark-stars", "01j-rings-splatter",
      "01k-ink-splatter", "02d-card-big-ghost", "02e-card-star-print", "04g-download-ghost-shaded",
      "07i-shadow-mask-white", "07j-shadow-dark-underwater", "07k-shadow-white-underwater",
      "07l-shadow-dark-hour", "08g-bighead-centred", "08h-bighead-small-burst", "08i-bighead-white-burst"],
};
const rnd_ = parseInt(process.argv[2], 10);
const names = ROUNDS[rnd_];
const labels: Record<string, string> = { "01b-masked-ghost-angular-small": "01b small (16/32 px art)" };
const cols = rnd_ === 2 ? 5 : 6;
const cw = 360;
const ch = rnd_ < 4 ? 470 : 545;
const w = cols * cw;
const h = ch * Math.ceil(names.length / cols);
let s = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${w}" height="${h}">` +
        `<rect width="${w}" height="${h}" fill="#8e8f93"/>`;
names.forEach((n, i) => {
  const x = (i % cols) * cw + 30;
  const y = Math.floor(i / cols) * ch + 20;
  s += `<image x="${x}" y="${y}" width="300" height="300" xlink:href="${n}.png"/>`;
  if (rnd_ < 4) {
    s += `<image x="${x + 90}" y="${y + 316}" width="64" height="64" xlink:href="${n}-64.png"/>`;
    s += `<image x="${x + 186}" y="${y + 332}" width="32" height="32" xlink:href="${n}-32.png"/>`;
  } else {  // from round 4: 64 and 32 px renders shown at 2x, nearest neighbour
    s += `<image x="${x + 40}" y="${y + 312}" width="128" height="128" image-rendering="optimizeSpeed" xlink:href="${n}-64.png"/>`;
    s += `<image x="${x + 196}" y="${y + 344}" width="64" height="64" image-rendering="optimizeSpeed" xlink:href="${n}-32.png"/>`;
  }
  const dash = n.indexOf("-");
  const label = n in labels ? labels[n] : n.slice(0, dash) + " " + n.slice(dash + 1);
  if (rnd_ < 4) {
    s += `<text x="${x + 150}" y="${y + 420}" text-anchor="middle" font-family="Helvetica Neue, Arial" ` +
         `font-weight="bold" font-size="20" fill="#222">${label}</text>`;
  } else {  // number and name on separate lines so the bigger type fits the column
    const sp = label.indexOf(" ");
    const num = label.slice(0, sp);
    const rest = label.slice(sp + 1);
    s += `<text x="${x + 150}" y="${y + 478}" text-anchor="middle" font-family="Helvetica Neue, Arial" ` +
         `font-weight="bold" font-size="30" fill="#222">${num}</text>` +
         `<text x="${x + 150}" y="${y + 508}" text-anchor="middle" font-family="Helvetica Neue, Arial" ` +
         `font-size="24" fill="#222">${rest}</text>`;
  }
});
s += "</svg>";
const p = join(OUT, `overview-round${rnd_}.svg`);
writeFileSync(p, s);
const zoom = rnd_ < 4 ? 1 : 1.2;  // from round 4 the sheet renders 20% bigger
render(p, join(OUT, `overview-round${rnd_}.png`), String(pyRound(w * zoom)));