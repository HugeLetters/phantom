import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Random } from "./pyrandom";

export { Random };

export type Pt = [number, number];
export type Attrs = Record<string, string | number>;

export const WORK = dirname(fileURLToPath(import.meta.url));
export const RENDER = join(WORK, "render/target/release/render");
export const OUT = join(WORK, "iter");
mkdirSync(OUT, { recursive: true });

export const RED = "#e60012";
export const SQ = 'x="100" y="100" width="824" height="824" rx="185" ry="185"';

/** Python-style modulo (the result takes the divisor's sign). */
export const mod = (a: number, b: number) => ((a % b) + b) % b;

/** Number with one decimal, trailing zeros dropped. */
export function f(v: number): string {
  if (Object.is(v, -0)) return "0";
  let t = v;
  // x.25 and x.75 are exact ties: Python rounds them to the even digit, toFixed rounds them up
  if (Number.isInteger(v * 4) && !Number.isInteger(v * 2)) {
    const lo = Math.floor(v * 10);
    t = (lo % 2 === 0 ? lo : lo + 1) / 10;
  }
  return t.toFixed(1).replace(/0+$/, "").replace(/\.$/, "");
}

export function pts(points: Pt[]): string {
  return points.map(([x, y]) => `${f(x)},${f(y)}`).join(" ");
}

export function poly(points: Pt[], attrs: Attrs = {}): string {
  const a = Object.entries(attrs)
    .map(([k, v]) => `${k.replaceAll("_", "-")}="${v}"`)
    .join(" ");
  return `<polygon points="${pts(points)}" ${a}/>`;
}

export function rot(points: Pt[], deg: number, cx = 512, cy = 512): Pt[] {
  const r = (deg * Math.PI) / 180;
  const c = Math.cos(r);
  const s = Math.sin(r);
  return points.map(([x, y]) => [cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c]);
}

export function burst(cx: number, cy: number, n: number, rOut: number, rIn: number, jitter = 0.0, seed = 1, phase = 0.0): Pt[] {
  const rnd = new Random(seed);
  const out: Pt[] = [];
  for (let i = 0; i < n * 2; i++) {
    let a = phase + (Math.PI * i) / n;
    let r = i % 2 === 0 ? rOut : rIn;
    r *= 1 + rnd.uniform(-jitter, jitter);
    a += (rnd.uniform(-jitter, jitter) * Math.PI) / n;
    out.push([cx + r * Math.cos(a), cy + r * Math.sin(a)]);
  }
  return out;
}

/** Dot grid (rotated) whose dot radius falls off with distance from (cx,cy). */
export function halftone(
  cx: number, cy: number, maxr: number, reach: number,
  { step = 28, color = "#000", angle = 45, opacity = 1.0, minr = 1.5 }: { step?: number; color?: string; angle?: number; opacity?: number; minr?: number } = {},
): string {
  const dots: string[] = [];
  const r = (angle * Math.PI) / 180;
  const c = Math.cos(r);
  const s = Math.sin(r);
  const n = Math.trunc(1400 / step);
  for (let i = -n; i < n; i++) {
    for (let j = -n; j < n; j++) {
      const u = i * step;
      const v = j * step;
      const x = 512 + u * c - v * s;
      const y = 512 + u * s + v * c;
      if (!(60 < x && x < 964 && 60 < y && y < 964)) continue;
      const d = Math.hypot(x - cx, y - cy);
      const rad = maxr * (1 - d / reach);
      if (rad > minr) dots.push(`<circle cx="${f(x)}" cy="${f(y)}" r="${f(rad)}"/>`);
    }
  }
  return `<g fill="${color}" opacity="${pyNum(opacity)}">` + dots.join("") + "</g>";
}

/** Python's str() of a float: whole numbers keep ".0". */
export function pyNum(v: number): string {
  return Number.isInteger(v) ? v.toFixed(1) : String(v);
}

export function svg(body: string, defs = ""): string {
  return (
    '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" ' +
    'width="1024" height="1024" viewBox="0 0 1024 1024">' +
    `<defs><clipPath id="sq"><rect ${SQ}/></clipPath>${defs}</defs>` +
    `<g clip-path="url(#sq)">${body}</g></svg>`
  );
}

/** Render an SVG to a PNG of the given width (resvg, via the small CLI in render/). */
export function render(input: string, output: string, width: number | string) {
  const p = Bun.spawnSync([RENDER, input, output, String(width)], { stdout: "inherit", stderr: "inherit" });
  if (p.exitCode !== 0) throw new Error(`render failed (${p.exitCode}): ${input}`);
}

export function write(name: string, content: string, sizes: number[] = [1024]): string {
  const p = join(OUT, name + ".svg");
  writeFileSync(p, content);
  for (const s of sizes) {
    const suffix = s === 1024 ? "" : `-${s}`;
    render(p, join(OUT, `${name}${suffix}.png`), s);
  }
  return p;
}

/** Side-by-side: 1024 render at 512, 64px at 4x and 32px at 8x (nearest neighbour), plus true size. */
export function preview(name: string) {
  const s =
    '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1150" height="540">' +
    '<rect width="1150" height="540" fill="#8a8a8a"/>' +
    `<image x="10" y="14" width="512" height="512" xlink:href="${name}.png"/>` +
    `<image x="540" y="14" width="256" height="256" image-rendering="optimizeSpeed" xlink:href="${name}-64.png"/>` +
    `<image x="820" y="14" width="256" height="256" image-rendering="optimizeSpeed" xlink:href="${name}-32.png"/>` +
    `<image x="540" y="300" width="64" height="64" xlink:href="${name}-64.png"/>` +
    `<image x="640" y="316" width="32" height="32" xlink:href="${name}-32.png"/>` +
    "</svg>";
  const p = join(OUT, name + "-preview.svg");
  writeFileSync(p, s);
  render(p, join(OUT, name + "-preview.png"), "1150");
}

export function mirror(points: Pt[], cx = 512): Pt[] {
  return points.map(([x, y]) => [2 * cx - x, y]);
}

/** Real-size sheet: 128/64/32/16 px on a light and a dark strip (Finder / Dock), plus 32px zoomed 6x. */
export function icon_sizes(name: string) {
  for (const s of [128, 16]) render(join(OUT, name + ".svg"), join(OUT, `${name}-${s}.png`), s);
  let row = "";
  for (const [y, bg] of [[0, "#ececec"], [220, "#1e1e1e"]] as const) {
    row += `<rect y="${y}" width="820" height="220" fill="${bg}"/>`;
    let x = 30;
    for (const s of [128, 64, 32, 16]) {
      row += `<image x="${x}" y="${y + 110 - Math.floor(s / 2)}" width="${s}" height="${s}" xlink:href="${name}-${s}.png"/>`;
      x += s + 40;
    }
  }
  row += `<image x="560" y="30" width="192" height="192" image-rendering="optimizeSpeed" xlink:href="${name}-32.png"/>`;
  const s =
    '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="820" height="440">' +
    row + "</svg>";
  const p = join(OUT, name + "-sizes.svg");
  writeFileSync(p, s);
  render(p, join(OUT, name + "-sizes.png"), 820);
}

// the 01 ghost and its faceted domino mask (01b), shared by later concepts
export const GHOST =
  "M292,500 C292,330 392,226 516,226 C648,226 736,330 736,490 " +
  "L742,640 L812,800 L700,738 L664,822 L594,730 L532,812 L480,722 L408,786 L384,700 L318,742 L300,620 Z";
const _half: Pt[] = [[514, 424], [466, 390], [340, 392], [214, 328], [268, 452], [346, 516], [452, 506], [514, 470]];
export const MASK: Pt[] = [..._half, ...mirror(_half.slice(1, -1), 514).reverse()];
export const MASK_EYE_L: Pt[] = [[308, 408], [478, 444], [458, 490], [364, 484]];
export const MASK_EYE_R = mirror(MASK_EYE_L, 514);

export const AZURE = "#14a5ec";
export const CYAN = "#7ff3ff";

/** Scattered glass fragments: (cx, cy, size) per shard. */
export function shards(
  spots: [number, number, number][],
  { seed = 7, colors = ["#7ff3ff", "#ffffff", "#2fd6ff"], opacity = 0.85 }: { seed?: number; colors?: string[]; opacity?: number } = {},
): string {
  const rnd = new Random(seed);
  let out = "";
  for (const [cx, cy, s] of spots) {
    const p: Pt[] = [[cx - s, cy - s * 0.4], [cx + s * 0.3, cy - s * 0.8], [cx + s, cy + s * 0.3], [cx - s * 0.2, cy + s * 0.7]];
    out += poly(rot(p, rnd.uniform(0, 360), cx, cy), { fill: rnd.choice(colors), opacity: pyNum(opacity) });
  }
  return out;
}

// round 3: simpler domino mask: one point per wing, soft dip at the bridge, rounded lens bottoms
export const MASK2 =
  "M236,332 L466,394 Q514,408 562,394 L792,332 L746,450 Q704,504 602,498 L514,464 " +
  "L426,498 Q324,504 282,450 Z";
export const MASK2_EYE_L = "M318,410 L470,438 Q452,480 398,478 Q346,474 318,410 Z";
export const MASK2_EYE_R = "M710,410 L558,438 Q576,480 630,478 Q682,474 710,410 Z";

// round 4: flat, straight-cut masks (few vertices, no curves); triangle eyes
const _half3: Pt[] = [[514, 420], [470, 398], [214, 344], [300, 488], [430, 502], [514, 464]];
export const MASK3: Pt[] = [..._half3, ...mirror(_half3.slice(1, -1), 514).reverse()];
export const MASK3_EYE_L: Pt[] = [[306, 414], [476, 440], [414, 486]];
export const MASK3_EYE_R = mirror(MASK3_EYE_L, 514);
// a single slanted blindfold band with knife-point ends
export const MASK4: Pt[] = [[196, 330], [840, 372], [800, 470], [240, 470]];
export const MASK4_EYE_L: Pt[] = [[306, 398], [472, 418], [420, 456]];
export const MASK4_EYE_R: Pt[] = [[722, 410], [556, 420], [606, 458]];

/** Concentric star outlines, largest first, alternating colors (P5-style tonal pattern). */
export function stars(
  cx: number, cy: number, n: number, r0: number, step: number, colors: string[],
  { ratio = 0.62, phase = -Math.PI / 2, rotate_step = 0.0 }: { ratio?: number; phase?: number; rotate_step?: number } = {},
): string {
  let out = "";
  let r = r0;
  let i = 0;
  while (r > step) {
    const p: Pt[] = [];
    for (let k = 0; k < n * 2; k++) {
      const a = phase + i * rotate_step + (Math.PI * k) / n;
      const rr = k % 2 === 0 ? r : r * ratio;
      p.push([cx + rr * Math.cos(a), cy + rr * Math.sin(a)]);
    }
    out += poly(p, { fill: colors[i % colors.length] });
    r -= step;
    i += 1;
  }
  return out;
}

export function rings(cx: number, cy: number, r0: number, step: number, colors: string[]): string {
  let out = "";
  let r = r0;
  let i = 0;
  while (r > 0) {
    out += `<circle cx="${f(cx)}" cy="${f(cy)}" r="${f(r)}" fill="${colors[i % colors.length]}"/>`;
    r -= step;
    i += 1;
  }
  return out;
}

/** Closed Catmull-Rom path through points. */
export function smooth(p: Pt[]): string {
  const n = p.length;
  let d = `M${f(p[0][0])},${f(p[0][1])} `;
  for (let i = 0; i < n; i++) {
    const p0 = p[mod(i - 1, n)];
    const p1 = p[i];
    const p2 = p[(i + 1) % n];
    const p3 = p[(i + 2) % n];
    const c1 = [p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6];
    const c2 = [p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6];
    d += `C${f(c1[0])},${f(c1[1])} ${f(c2[0])},${f(c2[1])} ${f(p2[0])},${f(p2[1])} `;
  }
  return d + "Z";
}

/** Ink splats: a blob with satellite drops and a few streaks per (cx, cy, size). */
export function splatter(spots: [number, number, number][], seed = 1, color = "#000"): string {
  const rnd = new Random(seed);
  let out = "";
  for (const [cx, cy, s] of spots) {
    const n = 9;
    const p: Pt[] = [];
    for (let i = 0; i < n; i++) {
      p.push([
        cx + s * Math.cos((2 * Math.PI * i) / n) * rnd.uniform(0.55, 1.15),
        cy + s * Math.sin((2 * Math.PI * i) / n) * rnd.uniform(0.55, 1.15),
      ]);
    }
    out += `<path d="${smooth(p)}" fill="${color}"/>`;
    for (let k = rnd.randint(7, 13); k > 0; k--) {
      const a = rnd.uniform(0, 2 * Math.PI);
      const d = s * rnd.uniform(1.3, 2.6);
      out += `<circle cx="${f(cx + d * Math.cos(a))}" cy="${f(cy + d * Math.sin(a))}" r="${f(s * rnd.uniform(0.06, 0.22))}" fill="${color}"/>`;
    }
    for (let k = rnd.randint(1, 3); k > 0; k--) {
      const a = rnd.uniform(0, 2 * Math.PI);
      const L = s * rnd.uniform(1.4, 2.4);
      const x1 = cx + L * Math.cos(a);
      const y1 = cy + L * Math.sin(a);
      const nx = -Math.sin(a) * s * 0.12;
      const ny = Math.cos(a) * s * 0.12;
      out += poly([[cx + nx, cy + ny], [x1, y1], [cx - nx, cy - ny]], { fill: color });
    }
  }
  return out;
}

// round 4, Persona 3 set: a draped "Shadow"-style ghost (hood-like head, cloak arms, trailing wisps)
// and an oval face mask with round hollow eyes
export const SHADOW =
  "M512,250 C620,250 690,330 690,430 C700,520 760,560 846,604 C800,640 762,650 730,662 " +
  "C770,722 800,792 830,852 C762,822 722,802 690,792 C690,842 670,882 640,912 " +
  "C612,862 592,832 570,822 C550,872 520,902 480,922 C470,872 460,842 440,822 " +
  "C400,862 360,882 300,892 C330,842 340,792 340,742 C300,722 240,692 184,662 " +
  "C250,622 300,582 330,522 C334,470 334,430 334,430 C334,330 404,250 512,250 Z";
export const OVAL_MASK = "M512,300 C580,300 616,360 616,430 C616,510 572,560 512,560 C452,560 408,510 408,430 C408,360 444,300 512,300 Z";
export const OVAL_EYES = '<circle cx="466" cy="414" r="27"/><circle cx="558" cy="414" r="27"/>';
export const OVAL_MOUTH = "M478,508 Q512,494 546,508 L546,516 Q512,504 478,516 Z";

// ---- round 5 ----
// MASK3 with smaller triangle eyes that stay clear of the mask's bottom edge
export const MASK3_EYE_SM_L: Pt[] = [[314, 418], [470, 440], [420, 478]];
export const MASK3_EYE_SM_R = mirror(MASK3_EYE_SM_L, 514);
// flame-wing mask: MASK3 whose wings break into sharp straight-cut flame tongues
const _half5: Pt[] = [[514, 420], [470, 398], [380, 384], [262, 296], [318, 380], [196, 318], [262, 400], [150, 360],
  [232, 430], [300, 488], [430, 502], [514, 464]];
export const MASK5: Pt[] = [..._half5, ...mirror(_half5.slice(1, -1), 514).reverse()];
// white flame inlays along each wing (the noisier version)
export const MASK5_INLAY_L: Pt[] = [[440, 410], [350, 396], [250, 318], [310, 394], [226, 352], [300, 408]];
export const MASK5_INLAY_R = mirror(MASK5_INLAY_L, 514);
// angular but calm eyes for the 04 and 08 ghosts (nearly level top edge, straight cuts)
export const CALM_EYE_L: Pt[] = [[350, 404], [486, 414], [474, 452], [366, 448]];

/** Spikier ink splats: a smooth core with a few long sharp spikes, droplets and streak trails. */
export function splatter2(spots: [number, number, number][], seed = 1, color = "#000"): string {
  const rnd = new Random(seed);
  let out = "";
  for (const [cx, cy, s] of spots) {
    const n = 11;
    const p: Pt[] = [];
    for (let i = 0; i < n; i++) {
      const a = (2 * Math.PI * i) / n + rnd.uniform(-0.15, 0.15);
      const r = s * rnd.uniform(0.6, 1.05);
      p.push([cx + r * Math.cos(a), cy + r * Math.sin(a)]);
    }
    out += `<path d="${smooth(p)}" fill="${color}"/>`;
    for (let k = rnd.randint(3, 6); k > 0; k--) {
      const a = rnd.uniform(0, 2 * Math.PI);
      const L = s * rnd.uniform(1.3, 2.3);
      const w = s * rnd.uniform(0.12, 0.25);
      const nx = -Math.sin(a) * w;
      const ny = Math.cos(a) * w;
      out += poly([[cx + nx, cy + ny], [cx + L * Math.cos(a), cy + L * Math.sin(a)], [cx - nx, cy - ny]], { fill: color });
      if (rnd.random() < 0.6) {
        const d = L + s * rnd.uniform(0.2, 0.6);
        out += `<circle cx="${f(cx + d * Math.cos(a))}" cy="${f(cy + d * Math.sin(a))}" r="${f(w * 0.9)}" fill="${color}"/>`;
      }
    }
    for (let k = rnd.randint(6, 12); k > 0; k--) {
      const a = rnd.uniform(0, 2 * Math.PI);
      const d = s * rnd.uniform(1.2, 2.8);
      out += `<circle cx="${f(cx + d * Math.cos(a))}" cy="${f(cy + d * Math.sin(a))}" r="${f(s * rnd.uniform(0.04, 0.16))}" fill="${color}"/>`;
    }
  }
  return out;
}

/**
 * Fill path d with a rim of color `rim` along its lower-right edge: the body is drawn in `rim`, then
 * again in `base` clipped to a copy shifted by (dx, dy). Cel-shade polygons are clipped the same way.
 */
export function rim_body(
  uid: string, d: string, base: string, rim: string,
  { shade = null, shade_pts = null, shade2 = null, shade2_pts = null, dx = -20, dy = -8 }:
    { shade?: string | null; shade_pts?: Pt[] | null; shade2?: string | null; shade2_pts?: Pt[] | null; dx?: number; dy?: number } = {},
): string {
  let shades = "";
  if (shade) shades += poly(shade_pts!, { fill: shade });
  if (shade2) shades += poly(shade2_pts!, { fill: shade2 });
  return (
    `<clipPath id="${uid}a"><path d="${d}"/></clipPath>` +
    `<clipPath id="${uid}b"><path d="${d}" transform="translate(${dx} ${dy})"/></clipPath>` +
    `<path d="${d}" fill="${rim}"/>` +
    `<g clip-path="url(#${uid}a)"><g clip-path="url(#${uid}b)">` +
    `<rect x="0" y="0" width="1024" height="1024" fill="${base}"/>${shades}</g></g>`
  );
}

// ---- round 6 ----
// MASK3 made more triangular: the bottom corners of each wing raised towards the wing tip
const _half6: Pt[] = [[514, 420], [470, 398], [214, 344], [324, 458], [440, 512], [514, 478]];
export const MASK6: Pt[] = [..._half6, ...mirror(_half6.slice(1, -1), 514).reverse()];
export const MASK6_EYE_L: Pt[] = [[322, 418], [472, 442], [424, 484]];
export const MASK6_EYE_R = mirror(MASK6_EYE_L, 514);
// flame-shaped eye holes: a rounded base by the nose, licking up and outward into a curled tip,
// with one small second tongue on the inner edge
export const FLAME_EYE_L =
  "M468,474 C444,490 384,490 354,466 C330,446 318,422 290,392 C330,404 356,402 382,418 " +
  "C390,402 402,394 422,390 C414,406 422,420 444,428 C460,436 474,450 468,474 Z";
export const FLAME_EYE_R =
  "M560,474 C584,490 644,490 674,466 C698,446 710,422 738,392 C698,404 672,402 646,418 " +
  "C638,402 626,394 606,390 C614,406 606,420 584,428 C568,436 554,450 560,474 Z";

export const GOLD_DEFS = `
<linearGradient id="gold" x1="0" y1="0" x2="1" y2="1">
  <stop offset="0" stop-color="#fff4cf"/><stop offset="0.22" stop-color="#e6b85c"/><stop offset="0.45" stop-color="#7a4a17"/>
  <stop offset="0.62" stop-color="#f3d27e"/><stop offset="0.8" stop-color="#a8692a"/><stop offset="1" stop-color="#ffe7a6"/>
</linearGradient>
<radialGradient id="glint" cx="0.5" cy="0.5" r="0.5">
  <stop offset="0" stop-color="#fff" stop-opacity="1"/><stop offset="0.35" stop-color="#fff6d8" stop-opacity="0.55"/>
  <stop offset="1" stop-color="#fff6d8" stop-opacity="0"/>
</radialGradient>
<radialGradient id="royalbg" cx="0.5" cy="0.45" r="0.75">
  <stop offset="0" stop-color="#ff2a1a"/><stop offset="0.6" stop-color="#d10010"/><stop offset="1" stop-color="#6e0008"/>
</radialGradient>
`;

/** Gold-filled polygon with ribbed bevel lines inset from its edge (like a stamped metal emblem). */
export function gold_ribbed(points: Pt[], ribs = 3, step = 14): string {
  const cx = points.reduce((a, p) => a + p[0], 0) / points.length;
  const cy = points.reduce((a, p) => a + p[1], 0) / points.length;
  let out = poly(points, { fill: "url(#gold)", stroke: "#3a1f06", stroke_width: 6, stroke_linejoin: "miter" });
  for (let i = 1; i <= ribs; i++) {
    const k = 1 - (i * step) / 180;
    const inset = points.map(([x, y]): Pt => [cx + (x - cx) * k, cy + (y - cy) * k]);
    out += poly(inset, { fill: "none", stroke: i % 2 ? "#5c3510" : "#fff1c2", stroke_width: 3, opacity: "0.7" });
  }
  return out;
}

/** Four-point star glint with a soft glow. */
export function sparkle(cx: number, cy: number, r: number, angle = 0): string {
  const t = r * 0.07;
  const p: Pt[] = [];
  for (let k = 0; k < 8; k++) {
    const a = (angle * Math.PI) / 180 + (Math.PI * k) / 4;
    const rr = k % 2 === 0 ? r : t;
    p.push([cx + rr * Math.cos(a), cy + rr * Math.sin(a)]);
  }
  return `<circle cx="${f(cx)}" cy="${f(cy)}" r="${f(r * 0.45)}" fill="url(#glint)"/>` + poly(p, { fill: "#fff" });
}

// ---- round 7 ----
// halfway between MASK3 (round 5's 01/02) and MASK6 (round 6's 25)
const _half7: Pt[] = [[514, 420], [470, 398], [214, 344], [312, 473], [435, 507], [514, 471]];
export const MASK7: Pt[] = [..._half7, ...mirror(_half7.slice(1, -1), 514).reverse()];
export const MASK7_EYE_L: Pt[] = [[318, 418], [471, 441], [422, 481]];
export const MASK7_EYE_R = mirror(MASK7_EYE_L, 514);
// eyes burning: an eye hole whose flame streams out past the outer corner of the mask in licking tongues
export const FLAME_OUT_L = "M470,442 C452,474 410,484 366,474 C300,458 230,400 176,336 C222,360 252,374 276,380 C262,366 258,352 262,334 C276,356 296,370 320,384 C322,370 330,358 344,350 C346,372 360,392 392,408 C420,418 450,426 470,442 Z";
export const FLAME_OUT_R = "M558,442 C576,474 618,484 662,474 C728,458 798,400 852,336 C806,360 776,374 752,380 C766,366 770,352 766,334 C752,356 732,370 708,384 C706,370 698,358 684,350 C682,372 668,392 636,408 C608,418 578,426 558,442 Z";

// ---- round 8 ----
/** Mirror an absolute-coordinate path (M/L/C/Z with x,y pairs) across x = cx. */
export function mirror_path(d: string, cx = 514): string {
  return d.replace(/(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?)/g, (_, x, y) => `${f(2 * cx - parseFloat(x))},${y}`);
}

/**
 * A flame tongue as a closed polygon: a cubic-bezier spine whose width tapers from w0 to 0, ending in a
 * hook that curls by `curl` degrees (positive turns clockwise on screen) over curl_len px.
 */
export function tongue(p0: Pt, p1: Pt, p2: Pt, p3: Pt, w0: number, curl = 150, curl_len = 36, n = 40): Pt[] {
  const bez = (t: number): Pt => {
    const u = 1 - t;
    return [
      u ** 3 * p0[0] + 3 * u * u * t * p1[0] + 3 * u * t * t * p2[0] + t ** 3 * p3[0],
      u ** 3 * p0[1] + 3 * u * u * t * p1[1] + 3 * u * t * t * p2[1] + t ** 3 * p3[1],
    ];
  };
  const spine: Pt[] = [];
  for (let i = 0; i <= n; i++) spine.push(bez(i / n));
  // hook: keep walking from the tip while turning
  const [ax, ay] = spine[spine.length - 2];
  const [bx, by] = spine[spine.length - 1];
  let ang = Math.atan2(by - ay, bx - ax);
  const steps = 14;
  let x = bx;
  let y = by;
  for (let i = 1; i <= steps; i++) {
    ang += (curl * Math.PI) / 180 / steps;
    x = x + (curl_len / steps) * Math.cos(ang);
    y = y + (curl_len / steps) * Math.sin(ang);
    spine.push([x, y]);
  }
  const total = spine.length - 1;
  const left: Pt[] = [];
  const right: Pt[] = [];
  spine.forEach(([px, py], i) => {
    const [qx, qy] = spine[Math.min(i + 1, total)];
    const [rx, ry] = spine[Math.max(i - 1, 0)];
    const dx = qx - rx;
    const dy = qy - ry;
    const L = Math.hypot(dx, dy) || 1;
    const nx = -dy / L;
    const ny = dx / L;
    const w = (w0 * (1 - i / total) ** 0.8) / 2;
    left.push([px + nx * w, py + ny * w]);
    right.push([px - nx * w, py - ny * w]);
  });
  return [...left, ...right.reverse()];
}

// burning eye for MASK7's left wing, built from tongues streaming towards the wing tip (mirror for the right)
export const FLAME_TONGUES_L: Pt[][] = [
  tongue([452, 452], [394, 448], [322, 420], [270, 388], 44, 210, 52),
  tongue([440, 474], [392, 482], [346, 468], [322, 442], 28, 200, 34),
  tongue([462, 434], [434, 420], [404, 412], [380, 404], 20, 190, 24),
];
export const FLAME_BASE_L = "M472,442 C458,474 430,488 398,484 C368,480 348,464 338,446 C372,436 420,430 472,442 Z";