import { poly, rim_body, OVAL_MASK, OVAL_EYES, OVAL_MOUTH, f, smooth, shards, write, svg, icon_sizes, GHOST, SHADOW, Random, type Pt } from "./lib";

// Round 5, Persona 3 set: both ghost shapes with the teal enemy-style mask, drawn with tapered ink
// lines, two-tone cel shading, blue sheen instead of outlines on dark bodies, and blue liquid flame
const [TEAL, TEAL_D, TEAL_L, HOLE] = ["#86e6ec", "#3fa9bd", "#d4fbff", "#06122e"];
const CEL: Pt[] = [[560, 150], [900, 150], [900, 960], [600, 960], [640, 560]];
const CEL2: Pt[] = [[660, 150], [900, 150], [900, 960], [700, 960], [730, 560]];


function mask(): string {
  return `
<clipPath id="mk"><path d="${OVAL_MASK}"/></clipPath>
<path d="${OVAL_MASK}" fill="#000" transform="translate(8 8)"/>
<path d="${OVAL_MASK}" fill="${TEAL}"/>
<g clip-path="url(#mk)">${poly([[530, 280], [700, 280], [700, 600], [540, 600]], { fill: TEAL_D })}
  ${poly([[430, 330], [470, 312], [446, 420], [426, 430]], { fill: TEAL_L })}</g>
<path d="${OVAL_MASK}" fill="none" stroke="#000" stroke-width="6"/>
<g fill="${HOLE}">${OVAL_EYES}</g><path d="${OVAL_MOUTH}" fill="${HOLE}"/>`;
}


function white_body(d: string, uid: string): string {
  // White body, blue-grey two-tone cel, ink line heavier on the shadow side (offset black copy).
  return `
<path d="${d}" fill="#000" transform="translate(14 10)"/>
<clipPath id="${uid}"><path d="${d}"/></clipPath>
<path d="${d}" fill="#fff"/>
<g clip-path="url(#${uid})">${poly(CEL, { fill: "#b9c6e2" })}${poly(CEL2, { fill: "#8d9fcf" })}</g>
<path d="${d}" fill="none" stroke="#000" stroke-width="6" stroke-linejoin="round"/>`;
}


function dark_body(d: string, uid: string, sheen: string = "#3f7dff", mid: string = "#16205a", base: string = "#05071a"): string {
  return rim_body(uid, d, base, sheen, { shade: mid, shade_pts: CEL, dx: -24, dy: 0 });
}


function flames(spots: [number, number, number, number, number][], color: string = "#1d3fd0", light: string = "#58a8ff", seed: number = 1): string {
  // Liquid flame tongues: (x, base_y, height, half_width, lean).
  function tongue(x: number, y: number, h: number, w: number, lean: number): string {
    // pointed at both ends: a curling liquid blade from (x, y) up to (x + lean, y - h)
    return (`M${f(x)},${f(y)} C${f(x - w)},${f(y - h * 0.3)} ${f(x + lean - w * 0.6)},${f(y - h * 0.7)} ${f(x + lean)},${f(y - h)} ` +
      `C${f(x + lean + w * 0.15)},${f(y - h * 0.6)} ${f(x + w * 0.7)},${f(y - h * 0.3)} ${f(x)},${f(y)} Z`);
  }
  let out = "";
  for (const [x, y, h, w, lean] of spots) {
    out += `<path d="${tongue(x, y, h, w, lean)}" fill="${color}"/>`;
    out += `<path d="${tongue(x + w * 0.15, y, h * 0.55, w * 0.45, lean * 0.6)}" fill="${light}" opacity="0.8"/>`;
  }
  return out;
}


function grad(id_: string, stops: [number, string][], x2: number = 0.25, y2: number = 1): string {
  const s = stops.map(([o, c]) => `<stop offset="${o}" stop-color="${c}"/>`).join("");
  return `<linearGradient id="${id_}" x1="0" y1="0" x2="${x2}" y2="${y2}">${s}</linearGradient>`;
}


function caustics(seed: number = 4, y0: number = 80, y1: number = 300, n: number = 30): string {
  const rnd = new Random(seed);
  let out = "";
  for (let _ = 0; _ < n; _++) {
    const cy = rnd.uniform(y0, y1);
    const k = 1 - (cy - y0) / (y1 - y0);
    const w = rnd.uniform(30, 80) * (0.5 + k);
    const h = rnd.uniform(10, 22) * (0.5 + k);
    const cx = rnd.uniform(90, 940);
    const p: Pt[] = [];
    for (let i = 0; i < 7; i++) {
      const px = cx + w * Math.cos(2 * Math.PI * i / 7) * rnd.uniform(0.6, 1.1);
      const py = cy + h * Math.sin(2 * Math.PI * i / 7) * rnd.uniform(0.6, 1.1);
      p.push([px, py]);
    }
    out += `<path d="${smooth(p)}" fill="#c4fcff" opacity="${(0.2 + 0.5 * k).toFixed(2)}"/>`;
  }
  return out;
}


const SKY = grad("sky", [[0, "#22c4ff"], [0.55, "#1488ec"], [1, "#1b2bc4"]]);
const SEA = grad("sea", [[0, "#36d8ff"], [0.3, "#138fea"], [1, "#1a1fb8"]], 0);
const WEDGE = poly([[0, 470], [620, 1024], [0, 1024]], { fill: "#000" });
const SPOTS: [number, number, number][] = [[250, 230, 24], [860, 690, 20], [820, 860, 14], [880, 470, 12], [330, 160, 12], [660, 920, 12]];
const SEA_SPOTS: [number, number, number][] = [[200, 520, 18], [860, 640, 18], [820, 860, 12], [240, 840, 14], [620, 930, 10]];
const G_PLACE = "translate(512 526) scale(0.8) rotate(-7) translate(-548 -524)";     // the 01 ghost
const S_PLACE = "translate(512 530) scale(0.86) rotate(-4) translate(-515 -586)";    // the draped Shadow
const HEM_FLAMES: [number, number, number, number, number][] = [[430, 820, 430, 110, -300], [600, 820, 430, 110, 300], [380, 930, 300, 80, -230], [660, 930, 300, 80, 230], [520, 960, 240, 60, 60]];
const G_FLAMES: [number, number, number, number, number][] = [[440, 780, 420, 110, -300], [640, 780, 420, 110, 300], [390, 880, 300, 80, -230], [690, 880, 300, 80, 230], [540, 900, 240, 60, 60]];


function out(name: string, body: string, defs: string): void {
  write(name, svg(body, defs), [1024, 64, 32]);
  icon_sizes(name);
}


function ghost(body: string): string {
  return `<g transform="${G_PLACE}">${body}${mask()}</g>`;
}


function shadow(body: string, behind: string = ""): string {
  return `<g transform="${S_PLACE}">${behind}${body}${mask()}</g>`;
}


out("r5-17-ghost-sky", `<rect width="1024" height="1024" fill="url(#sky)"/>${WEDGE}${shards(SPOTS)}
${ghost(white_body(GHOST, 'g1'))}`, SKY);
out("r5-18-ghost-water", `<rect width="1024" height="1024" fill="url(#sea)"/>${caustics()}${shards(SEA_SPOTS)}
${ghost(white_body(GHOST, 'g2'))}`, SEA);
out("r5-19-ghost-flame", `<rect width="1024" height="1024" fill="url(#sea)"/>${caustics()}${shards(SEA_SPOTS)}
<g transform="${G_PLACE}">${flames(G_FLAMES)}${dark_body(GHOST, 'g3')}${mask()}</g>`, SEA);
out("r5-20-shadow-flame", `<rect width="1024" height="1024" fill="url(#sea)"/>${caustics()}${shards(SEA_SPOTS)}
${shadow(dark_body(SHADOW, 's1'), flames(HEM_FLAMES))}`, SEA);
out("r5-21-shadow-white", `<rect width="1024" height="1024" fill="url(#sea)"/>${caustics()}${shards(SEA_SPOTS)}
${shadow(white_body(SHADOW, 's2'))}`, SEA);
out("r5-22-shadow-sky", `<rect width="1024" height="1024" fill="url(#sky)"/>${WEDGE}${shards(SPOTS)}
${shadow(dark_body(SHADOW, 's3'), flames(HEM_FLAMES))}`, SKY);

// Dark Hour: green moon; sheen in sickly green instead of blue
const DARK = (grad("dh", [[0, "#2c4a1c"], [1, "#081208"]], 0)
  + '<radialGradient id="gm" cx="0.45" cy="0.4" r="0.6"><stop offset="0" stop-color="#f4ff9a"/>'
  + '<stop offset="0.7" stop-color="#c6e65a"/><stop offset="1" stop-color="#8fbf3a"/></radialGradient>');
const rnd = new Random(5);
let MOTTLE = "";
for (let _ = 0; _ < 18; _++) {
  MOTTLE += `<circle cx="${f(rnd.uniform(300, 880))}" cy="${f(rnd.uniform(120, 560))}" r="${f(rnd.uniform(14, 50))}" ` +
    `fill="#9dc24a" opacity="${rnd.uniform(0.25, 0.55).toFixed(2)}"/>`;
}
const MOON = `<circle cx="600" cy="380" r="300" fill="url(#gm)"/><clipPath id="moon"><circle cx="600" cy="380" r="300"/></clipPath><g clip-path="url(#moon)">${MOTTLE}</g>`;
out("r5-23-hour-shadow", `<rect width="1024" height="1024" fill="url(#dh)"/>${MOON}
${shadow(dark_body(SHADOW, 's4', "#b9e85a", "#14301c", "#040806"))}`, DARK);
out("r5-24-hour-ghost", `<rect width="1024" height="1024" fill="url(#dh)"/>${MOON}
<g transform="${G_PLACE}">${dark_body(GHOST, 'g5', "#b9e85a", "#14301c", "#040806")}${mask()}</g>`, DARK);