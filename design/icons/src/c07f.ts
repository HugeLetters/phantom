import { Random, poly, shards, f, write, svg, icon_sizes, GHOST, MASK2, MASK2_EYE_L, MASK2_EYE_R } from "./lib";
import type { Pt } from "./lib";

// Persona 3 set, round 3: 07d's cel-shaded masked ghost (with the simpler glasses) on new backgrounds,
// plus a flat cyan silhouette version
const SHADE: Pt[] = [[600, 150], [900, 150], [900, 900], [640, 900], [700, 560]];

function ghost(o: { fill?: string; shade?: string; mask?: string; eyes?: string; outline?: string; place?: string } = {}): string {
  const fill = o.fill ?? "#fff";
  const shade = o.shade ?? "#b4c2dc";
  const mask = o.mask ?? "#000";
  const eyes = o.eyes ?? "#fff";
  const outline = o.outline ?? "#fff";
  const place = o.place ?? "rotate(-9 512 512)";
  return `
<g transform="${place}">
  <clipPath id="gc"><path d="${GHOST}"/></clipPath>
  <path d="${GHOST}" fill="${fill}"/>
  <g clip-path="url(#gc)">${poly(SHADE, { fill: shade })}</g>
  <path d="${MASK2}" fill="${mask}" stroke="${outline}" stroke-width="22" stroke-linejoin="round" paint-order="stroke"/>
  <path d="${MASK2_EYE_L}" fill="${eyes}"/><path d="${MASK2_EYE_R}" fill="${eyes}"/>
</g>`;
}

function grad(id_: string, stops: [number, string][], x2: number = 0.25, y2: number = 1): string {
  let s = "";
  for (const [o, c] of stops) s += `<stop offset="${o}" stop-color="${c}"/>`;
  return `<linearGradient id="${id_}" x1="0" y1="0" x2="${x2}" y2="${y2}">${s}</linearGradient>`;
}

function out(name: string, body: string, defs: string): void {
  write(name, svg(body, defs), [1024, 64, 32]);
  icon_sizes(name);
}

const SKY = grad("sky", [[0, "#22c4ff"], [0.55, "#1488ec"], [1, "#1b2bc4"]]);

// 07f: gradient + the black diagonal wedge from the key art, shards
const spots: [number, number, number][] = [[250, 230, 26], [860, 690, 22], [820, 860, 14], [880, 470, 12], [330, 160, 12], [620, 900, 12]];
const dark: [number, number, number][] = [[170, 840, 24], [300, 930, 14], [130, 640, 12], [420, 960, 10]];
out("07f-p3-gradient-wedge", `
<rect x="0" y="0" width="1024" height="1024" fill="url(#sky)"/>
${poly([[0, 400], [700, 1024], [0, 1024]], { fill: "#000" })}
${shards(spots)}
${shards(dark, { seed: 3, colors: ["#3a3f9e", "#5a4fc0"], opacity: 0.9 })}
${ghost()}
`, SKY);

// 07g: big moon behind dark window bars, ghost as a flat cyan silhouette with a navy mask
let rnd = new Random(5);
let mottle = "";
for (let _ = 0; _ < 22; _++) {
  const a = f(rnd.uniform(380, 900));
  const b = f(rnd.uniform(120, 640));
  const c = f(rnd.uniform(14, 60));
  const op = rnd.uniform(0.25, 0.6).toFixed(2);
  mottle += `<circle cx="${a}" cy="${b}" r="${c}" ` +
    `fill="#a9c2ee" opacity="${op}"/>`;
}
const NIGHT = grad("night", [[0, "#2d64e0"], [1, "#0a1666"]]) + '<clipPath id="moon"><circle cx="640" cy="380" r="290"/></clipPath>';
out("07g-p3-moon-window", `
<rect x="0" y="0" width="1024" height="1024" fill="url(#night)"/>
<circle cx="640" cy="380" r="290" fill="#e6f0ff"/>
<g clip-path="url(#moon)">${mottle}</g>
<g fill="#0b1650"><rect x="560" y="0" width="40" height="1024"/><rect x="0" y="470" width="1024" height="40"/>
  <rect x="140" y="0" width="34" height="1024"/></g>
${ghost({
  fill: "#4cc4f4", shade: "#2c9fe0", mask: "#0b1650", eyes: "#e6f0ff", outline: "#4cc4f4",
  place: "translate(500 560) scale(0.86) rotate(-6) translate(-548 -524)",
})}
`, NIGHT);

// 07h: underwater, cyan surface with caustic light and light shafts, ghost sinking
rnd = new Random(4);
let caustics = "";

function blob(cx: number, cy: number, w: number, h: number, n: number = 7): string {
  // Smooth irregular closed shape (Catmull-Rom through jittered points on an ellipse).
  const p: Pt[] = [];
  for (let i = 0; i < n; i++) {
    const x = cx + w * Math.cos(2 * Math.PI * i / n) * rnd.uniform(0.6, 1.1);
    const y = cy + h * Math.sin(2 * Math.PI * i / n) * rnd.uniform(0.6, 1.1);
    p.push([x, y]);
  }
  let d = `M${f(p[0][0])},${f(p[0][1])} `;
  for (let i = 0; i < n; i++) {
    const p0 = p[(i - 1 + n) % n], p1 = p[i], p2 = p[(i + 1) % n], p3 = p[(i + 2) % n];
    const c1: Pt = [p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6];
    const c2: Pt = [p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6];
    d += `C${f(c1[0])},${f(c1[1])} ${f(c2[0])},${f(c2[1])} ${f(p2[0])},${f(p2[1])} `;
  }
  return d + "Z";
}

for (let _ = 0; _ < 34; _++) {
  const cy = rnd.uniform(80, 320);
  const k = 1 - (cy - 80) / 300;
  const a = rnd.uniform(90, 940);
  const w = rnd.uniform(30, 80) * (0.5 + k);
  const h = rnd.uniform(10, 22) * (0.5 + k);
  caustics += `<path d="${blob(a, cy, w, h)}" ` +
    `fill="#c4fcff" opacity="${(0.25 + 0.5 * k).toFixed(2)}"/>`;
}
let rays = "";
for (const [x, w] of [[300, 40], [520, 70], [700, 30]] as [number, number][]) {
  rays += poly([[x, 100], [x + w, 100], [x + w + 120, 1024], [x + 60, 1024]], { fill: "#bff6ff", opacity: "0.12" });
}
const SEA = grad("sea", [[0, "#36d8ff"], [0.3, "#138fea"], [1, "#1a1fb8"]], 0);
out("07h-p3-underwater", `
<rect x="0" y="0" width="1024" height="1024" fill="url(#sea)"/>
${rays}
${caustics}
${shards([[200, 560, 20], [860, 640, 18], [820, 860, 12], [240, 820, 14], [600, 920, 10]])}
${ghost({ place: "translate(512 580) scale(0.82) rotate(-9) translate(-548 -524)" })}
`, SEA);