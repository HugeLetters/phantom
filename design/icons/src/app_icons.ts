// Shippable app icons: renders every iconset size of each pick from picks/<id>.svg, packs it into
// ../app/<id>.icns with iconutil, and writes ../app/app-icons.json, the manifest the app reads.
// Also writes iter/app-check.png: each .icns's own 16 and 32 px images (and 32 at 6x) on light and dark.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { OUT, WORK, render } from "./lib";

export const ICONS_DIR = join(WORK, "..");
const APP = join(ICONS_DIR, "app");

// (id, name, theme, design number) in picker order; the source is picks/<id>.svg
export const ICONS: [string, string, string, number][] = [
  ["phantom", "Phantom", "phantom", 74],
  ["dark-hour", "Dark Hour", "persona-3-reload", 36],
  ["full-moon", "Full Moon", "persona-3-reload", 37],
  ["memento-mori-dark-hour", "Memento Mori (Dark Hour)", "persona-3-reload", 79],
  ["memento-mori", "Memento Mori", "persona-3-reload", 40],
  ["sea-of-souls-dark-hour", "Sea of Souls (Dark Hour)", "persona-3-reload", 80],
  ["sea-of-souls", "Sea of Souls", "persona-3-reload", 55],
  ["phantom-thief", "Phantom Thief", "persona-5", 46],
  ["phantom-thief-alt", "Phantom Thief (Alt)", "persona-5", 82],
  ["phantom-thief-alt-2", "Phantom Thief (Alt 2)", "persona-5", 87],
  ["calling-card", "Calling Card", "persona-5", 51],
  ["calling-card-alt", "Calling Card (Alt)", "persona-5", 50],
  ["calling-card-alt-2", "Calling Card (Alt 2)", "persona-5", 84],
  ["black-mask", "Black Mask", "persona-5", 85],
];
const DEFAULT = "phantom"; // compiled into the bundle; the only one macOS 26 restyles for dark and tinted
// designed light/dark pairs as (name, dark, light); the name is the picker's short label for the pair
export const PAIRS: [string, string, string][] = [
  ["Dark Hour", "dark-hour", "full-moon"],
  ["Memento Mori", "memento-mori-dark-hour", "memento-mori"],
  ["Sea of Souls", "sea-of-souls-dark-hour", "sea-of-souls"],
  ["Phantom Thief (Alt)", "phantom-thief-alt", "phantom-thief"],
  ["Phantom Thief (Alt 2)", "phantom-thief-alt-2", "phantom-thief"],
  ["Calling Card", "calling-card", "black-mask"],
];
// each theme's own icon, used by "Follow theme": one icon, or a (dark, light) pair
const THEMES: Record<string, string | [string, string]> = {
  phantom: "phantom",
  "persona-3-reload": ["dark-hour", "full-moon"],
  "persona-5": ["calling-card", "black-mask"],
};
// iconset file name -> pixel size
const ICONSET: [string, number][] = [16, 32, 128, 256, 512].flatMap((s) =>
  [1, 2].map((x): [string, number] => [`icon_${s}x${s}${x === 2 ? "@2x" : ""}.png`, s * x]),
);

const side = (v: string | [string, string]) => (typeof v === "string" ? { icon: v } : { dark: v[0], light: v[1] });

function manifest() {
  return {
    default: DEFAULT,
    icons: ICONS.map(([id, name, theme]) => ({ id, name, theme, file: `${id}.icns` })),
    pairs: PAIRS.map(([name, dark, light]) => ({ name, dark, light })),
    themes: Object.fromEntries(Object.entries(THEMES).map(([t, v]) => [t, side(v)])),
  };
}

function run(cmd: string[]) {
  const p = Bun.spawnSync(cmd, { stdout: "inherit", stderr: "inherit" });
  if (p.exitCode !== 0) throw new Error(`${cmd.join(" ")} failed (${p.exitCode})`);
}

function buildIcns(id: string) {
  const src = join(ICONS_DIR, "picks", id + ".svg");
  const tmp = mkdtempSync(join(tmpdir(), "icns-"));
  try {
    const iconset = join(tmp, id + ".iconset");
    mkdirSync(iconset);
    for (const [fname, px] of ICONSET) render(src, join(iconset, fname), px);
    run(["iconutil", "-c", "icns", iconset, "-o", join(APP, id + ".icns")]);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

/** Unpack each .icns again and lay out its 16 and 32 px images, so the check is of what ships. */
function checkSheet() {
  const tmp = mkdtempSync(join(tmpdir(), "icns-check-"));
  const cw = 330;
  const rh = 130;
  let s = "";
  ICONS.forEach(([id, name, , num], k) => {
    const iconset = join(tmp, id + ".iconset");
    run(["iconutil", "-c", "iconset", join(APP, id + ".icns"), "-o", iconset]);
    const x = (k % 4) * cw;
    const y = Math.floor(k / 4) * (2 * rh + 50);
    s +=
      `<text x="${x + 10}" y="${y + 34}" font-family="Helvetica Neue, Arial" font-size="22" fill="#111">` +
      `<tspan font-weight="bold">${num}</tspan> ${name}</text>`;
    ["#ececec", "#1e1e1e"].forEach((bg, j) => {
      const yy = y + 50 + j * rh;
      s += `<rect x="${x}" y="${yy}" width="${cw - 10}" height="${rh}" fill="${bg}"/>`;
      s += `<image x="${x + 20}" y="${yy + 57}" width="16" height="16" xlink:href="${iconset}/icon_16x16.png"/>`;
      s += `<image x="${x + 56}" y="${yy + 49}" width="32" height="32" xlink:href="${iconset}/icon_32x32.png"/>`;
      s += `<image x="${x + 110}" y="${yy + 49}" width="32" height="32" xlink:href="${iconset}/icon_16x16@2x.png"/>`;
      const zoom = j === 0 ? "icon_16x16.png" : "icon_32x32.png";
      s +=
        `<image x="${x + 170}" y="${yy + 5}" width="120" height="120" image-rendering="optimizeSpeed" ` +
        `xlink:href="${iconset}/${zoom}"/>`;
    });
  });
  const rows = Math.ceil(ICONS.length / 4);
  const w = 4 * cw;
  const h = rows * (2 * rh + 50);
  s =
    `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${w}" height="${h}">` +
    `<rect width="${w}" height="${h}" fill="#8e8f93"/>${s}</svg>`;
  const p = join(OUT, "app-check.svg");
  writeFileSync(p, s);
  render(p, join(OUT, "app-check.png"), w);
  rmSync(tmp, { recursive: true, force: true });
}

if (import.meta.main) {
  mkdirSync(APP, { recursive: true });
  for (const [id] of ICONS) buildIcns(id);
  writeFileSync(join(APP, "app-icons.json"), JSON.stringify(manifest(), null, 2) + "\n");
  checkSheet();
}