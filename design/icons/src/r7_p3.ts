import { Random, poly, f, svg, write, icon_sizes, rim_body, OVAL_MASK, OVAL_EYES, OVAL_MOUTH, SHADOW, smooth, shards } from "./lib";

// Round 7, Persona 3 set (55-58): helpers copied from r6_p3.py (that script draws on import); new scenes below
const [TEAL, TEAL_D, TEAL_L, HOLE] = ["#86e6ec", "#3fa9bd", "#d4fbff", "#06122e"];
const CEL: [number, number][] = [[560, 150], [900, 150], [900, 960], [600, 960], [640, 560]];
const CEL2: [number, number][] = [[660, 150], [900, 150], [900, 960], [700, 960], [730, 560]];
const PLACE = "translate(512 540) scale(0.86) rotate(-4) translate(-515 -586)";
const MASK_SCALE = "translate(512 430) scale(1.12) translate(-512 -430)";


function mask(): string {
  return `<g transform="${MASK_SCALE}">
<clipPath id="mk"><path d="${OVAL_MASK}"/></clipPath>
<path d="${OVAL_MASK}" fill="#000" transform="translate(7 7)"/>
<path d="${OVAL_MASK}" fill="${TEAL}"/>
<g clip-path="url(#mk)">${poly([[530, 280], [700, 280], [700, 600], [540, 600]], { fill: TEAL_D })}
  ${poly([[430, 330], [470, 312], [446, 420], [426, 430]], { fill: TEAL_L })}</g>
<path d="${OVAL_MASK}" fill="none" stroke="#000" stroke-width="5"/>
<g fill="${HOLE}">${OVAL_EYES}</g><path d="${OVAL_MOUTH}" fill="${HOLE}"/></g>`;
}


function white_body(uid: string): string {
  return `
<path d="${SHADOW}" fill="#000" transform="translate(14 10)"/>
<clipPath id="${uid}"><path d="${SHADOW}"/></clipPath>
<path d="${SHADOW}" fill="#fff"/>
<g clip-path="url(#${uid})">${poly(CEL, { fill: "#b9c6e2" })}${poly(CEL2, { fill: "#8d9fcf" })}</g>
<path d="${SHADOW}" fill="none" stroke="#000" stroke-width="6" stroke-linejoin="round"/>`;
}


function dark_body(uid: string, sheen: string, mid: string, base: string, extra: string = ""): string {
  return rim_body(uid, SHADOW, base, sheen, { shade: mid, shade_pts: CEL, dx: -24, dy: 0 }) + extra;
}


function veins(seed: number = 3, color: string = "#6ff3ff"): string {
  // Branching glowing lines clipped to the body (from the boss reference).
  const rnd = new Random(seed);
  const paths: string[] = [];
  for (const [sx, sy] of [[400, 640], [560, 700], [470, 820], [650, 600], [380, 760]] as [number, number][]) {
    let x = sx, y = sy, a = rnd.uniform(0, 2 * Math.PI);
    let d = `M${f(x)},${f(y)}`;
    for (let _ = 0; _ < 9; _++) {
      a += rnd.uniform(-0.9, 0.9);
      const nx = x + 34 * Math.cos(a);
      const ny = y + 34 * Math.sin(a);
      x = nx;
      y = ny;
      d += ` L${f(x)},${f(y)}`;
    }
    paths.push(d);
  }
  const lines = paths.map((p) => `<path d="${p}"/>`).join("");
  return (`<clipPath id="vc"><path d="${SHADOW}"/></clipPath><g clip-path="url(#vc)" fill="none" stroke-linecap="round" stroke-linejoin="round">` +
    `<g stroke="${color}" stroke-width="16" opacity="0.35" filter="url(#vb)">${lines}</g>` +
    `<g stroke="${color}" stroke-width="6">${lines}</g></g>`);
}


function moon(cx: number, cy: number, r: number, fill_id: string, mottle_color: string, seed: number = 5): string {
  const rnd = new Random(seed);
  let m = "";
  for (let _ = 0; _ < 18; _++) {
    const a = f(rnd.uniform(cx - r * 0.9, cx + r * 0.9));
    const b = f(rnd.uniform(cy - r * 0.9, cy + r * 0.9));
    const c = f(rnd.uniform(r * 0.05, r * 0.17));
    const o = rnd.uniform(0.25, 0.55).toFixed(2);
    m += `<circle cx="${a}" cy="${b}" ` +
      `r="${c}" fill="${mottle_color}" opacity="${o}"/>`;
  }
  return (`<circle cx="${cx}" cy="${cy}" r="${r}" fill="url(#${fill_id})"/>` +
    `<clipPath id="moonc"><circle cx="${cx}" cy="${cy}" r="${r}"/></clipPath><g clip-path="url(#moonc)">${m}</g>`);
}


function grad(id_: string, stops: [number, string][], x2: number = 0.25, y2: number = 1): string {
  const s = stops.map(([o, c]) => `<stop offset="${o}" stop-color="${c}"/>`).join("");
  return `<linearGradient id="${id_}" x1="0" y1="0" x2="${x2}" y2="${y2}">${s}</linearGradient>`;
}


function out(name: string, body: string, defs: string): void {
  write(name, svg(body, defs), [1024, 64, 32]);
  icon_sizes(name);
}


function caustics(seed: number = 4, y0: number = 80, y1: number = 300, n: number = 30): string {
  const rnd = new Random(seed);
  let out_ = "";
  for (let _ = 0; _ < n; _++) {
    const cy = rnd.uniform(y0, y1);
    const k = 1 - (cy - y0) / (y1 - y0);
    const w = rnd.uniform(30, 80) * (0.5 + k);
    const h = rnd.uniform(10, 22) * (0.5 + k);
    const cx = rnd.uniform(90, 940);
    const p: [number, number][] = [];
    for (let i = 0; i < 7; i++) {
      const px = cx + w * Math.cos(2 * Math.PI * i / 7) * rnd.uniform(0.6, 1.1);
      const py = cy + h * Math.sin(2 * Math.PI * i / 7) * rnd.uniform(0.6, 1.1);
      p.push([px, py]);
    }
    out_ += `<path d="${smooth(p)}" fill="#c4fcff" opacity="${(0.2 + 0.5 * k).toFixed(2)}"/>`;
  }
  return out_;
}


const SEA = grad("sea", [[0, "#36d8ff"], [0.3, "#138fea"], [1, "#1a1fb8"]], 0);
const WATER = '<rect width="1024" height="1024" fill="url(#sea)"/>' + caustics() + shards(
  [[200, 520, 18], [860, 640, 18], [820, 860, 12], [240, 840, 14], [620, 930, 10]]);
const KEYART = ('<rect width="1024" height="1024" fill="#14a5ec"/>' + poly([[0, 470], [620, 1024], [0, 1024]], { fill: "#000" })
  + shards([[250, 230, 26], [860, 690, 22], [820, 860, 16], [880, 470, 14], [330, 160, 14], [660, 920, 12], [150, 600, 12]]));
const WATER_WEDGE = ('<rect width="1024" height="1024" fill="url(#sea)"/>' + caustics()
  + poly([[0, 560], [520, 1024], [0, 1024]], { fill: "#000" })
  + shards([[200, 520, 18], [860, 640, 18], [820, 860, 12], [620, 930, 10]]));
const DARK = dark_body("a", "#7fb2ff", "#16205a", "#05071a");

// 55: round 6's 37 (dark Shadow, blue sheen) on round 5's 21 underwater background
out("r7-55-shadow-dark-water", WATER + `<g transform="${PLACE}">${DARK}${mask()}</g>`, SEA);
// 56: round 6's 40 with the white Shadow
out("r7-56-shadow-white-keyart", KEYART + `<g transform="${PLACE}">${white_body("b")}${mask()}</g>`, "");
// 57: 40's composition (wedge, shards) under 21's water, dark Shadow
out("r7-57-dark-water-wedge", WATER_WEDGE + `<g transform="${PLACE}">${dark_body("c", "#7fb2ff", "#16205a", "#05071a")}${mask()}</g>`, SEA);
// 58: the same with the white Shadow
out("r7-58-white-water-wedge", WATER_WEDGE + `<g transform="${PLACE}">${white_body("d")}${mask()}</g>`, SEA);