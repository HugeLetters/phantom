import { OVAL_MASK, OVAL_EYES, OVAL_MOUTH, SHADOW, poly, rim_body, f, Random, svg, write, icon_sizes, shards } from "./lib";
import type { Pt } from "./lib";

// Round 6, Persona 3 set (36-40): the draped Shadow only, bigger mask, moons instead of water/flames
const [TEAL, TEAL_D, TEAL_L, HOLE] = ["#86e6ec", "#3fa9bd", "#d4fbff", "#06122e"];
const CEL: Pt[] = [[560, 150], [900, 150], [900, 960], [600, 960], [640, 560]];
const CEL2: Pt[] = [[660, 150], [900, 150], [900, 960], [700, 960], [730, 560]];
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
    let x = sx, y = sy;
    let a = rnd.uniform(0, 2 * Math.PI);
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
    m += `<circle cx="${f(rnd.uniform(cx - r * 0.9, cx + r * 0.9))}" cy="${f(rnd.uniform(cy - r * 0.9, cy + r * 0.9))}" ` +
      `r="${f(rnd.uniform(r * 0.05, r * 0.17))}" fill="${mottle_color}" opacity="${rnd.uniform(0.25, 0.55).toFixed(2)}"/>`;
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


const BLUR = '<filter id="vb" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="8"/></filter>';
const DARK_HOUR = (grad("dh", [[0, "#2c4a1c"], [1, "#081208"]], 0)
  + '<radialGradient id="gm" cx="0.45" cy="0.4" r="0.6"><stop offset="0" stop-color="#f4ff9a"/>'
  + '<stop offset="0.7" stop-color="#c6e65a"/><stop offset="1" stop-color="#8fbf3a"/></radialGradient>');
const NIGHT = (grad("night", [[0, "#2d64e0"], [1, "#0a1666"]], 0)
  + '<radialGradient id="bm" cx="0.42" cy="0.38" r="0.65"><stop offset="0" stop-color="#f4f9ff"/>'
  + '<stop offset="0.75" stop-color="#cfe0ff"/><stop offset="1" stop-color="#9dbbf0"/></radialGradient>');

// 36: round 5's 23 (Dark Hour) with the bigger mask
out("r6-36-hour-shadow", `<rect width="1024" height="1024" fill="url(#dh)"/>${moon(600, 380, 300, "gm", "#9dc24a")}
<g transform="${PLACE}">${dark_body("a", "#b9e85a", "#14301c", "#040806")}${mask()}</g>`, DARK_HOUR);
// 37: the same scene with a pale blue P3 moon on a night-blue sky, blue sheen
out("r6-37-blue-moon-shadow", `<rect width="1024" height="1024" fill="url(#night)"/>${moon(600, 380, 300, "bm", "#a9c2ee")}
<g transform="${PLACE}">${dark_body("b", "#7fb2ff", "#16205a", "#05071a")}${mask()}</g>`, NIGHT);
// 38: the white Shadow (round 5's 21) against the blue moon, so the white body has a dark sky around it
out("r6-38-blue-moon-white", `<rect width="1024" height="1024" fill="url(#night)"/>${moon(640, 360, 280, "bm", "#a9c2ee")}
<g transform="${PLACE}">${white_body("c")}${mask()}</g>`, NIGHT);
// 39: dark Shadow with glowing cyan veins under the blue moon
out("r6-39-vein-shadow", `<rect width="1024" height="1024" fill="url(#night)"/>${moon(600, 380, 300, "bm", "#a9c2ee")}
<g transform="${PLACE}">${dark_body("d", "#7fb2ff", "#16205a", "#05071a", veins())}${mask()}</g>`, NIGHT + BLUR);
// 40: key-art composition without water or flames: flat azure, black wedge, shards, dark Shadow
out("r6-40-keyart-shadow", `<rect width="1024" height="1024" fill="#14a5ec"/>
${poly([[0, 470], [620, 1024], [0, 1024]], { fill: "#000" })}
${shards([[250, 230, 26], [860, 690, 22], [820, 860, 16], [880, 470, 14], [330, 160, 14], [660, 920, 12], [150, 600, 12]], {})}
<g transform="${PLACE}">${dark_body("e", "#7fb2ff", "#16205a", "#05071a")}${mask()}</g>`, "");