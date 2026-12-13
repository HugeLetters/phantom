import { poly, burst, MASK6, MASK6_EYE_L, MASK6_EYE_R, mirror, RED, halftone, write, svg, icon_sizes, f, FLAME_EYE_L, FLAME_EYE_R } from "./lib";
import type { Pt } from "./lib";

// Round 6, download ghost (31-32) and keyhole ghost (33-34): open triangle eyes / the mask instead of slits
const SMALL_BURST = poly(burst(512, 540, 12, 330, 262, 0.16, 3, 0.2), { fill: "#000" });


function tri_eyes(cx: number, cy: number, s: number, color: string): string {
  /** MASK6's triangle eyes as bare eyes, centred on (cx, cy) and scaled by s. */
  const L: Pt[] = MASK6_EYE_L.map(([x, y]) => [cx + (x - 514) * s, cy + (y - 446) * s] as Pt);
  return poly(L, { fill: color }) + poly(mirror(L, cx), { fill: color });
}


function red_bg(): string {
  return (`<rect x="0" y="0" width="1024" height="1024" fill="${RED}"/>`
    + halftone(120, 930, 13, 640, { step: 30 }) + halftone(920, 100, 10, 420, { step: 30 }));
}


function out(name: string, body: string): void {
  write(name, svg(body), [1024, 64, 32]);
  icon_sizes(name);
}


const arrow = ("M292,560 L292,420 C292,282 390,196 512,196 C634,196 732,282 732,420 L732,560 "
  + "L836,520 L776,620 L512,856 L248,620 L188,520 Z");
out("r6-31-download-mask", red_bg() + SMALL_BURST + `
<g transform="translate(512 526) rotate(-10) scale(0.9) translate(-512 -526)">
<path d="${arrow}" fill="#fff"/>
<g transform="translate(-2 -6)">${poly(MASK6, { fill: "#000", stroke: "#fff", stroke_width: 22, stroke_linejoin: "miter", stroke_miterlimit: 3, paint_order: "stroke" })}${poly(MASK6_EYE_L, { fill: "#fff" })}${poly(MASK6_EYE_R, { fill: "#fff" })}</g>
</g>`);
// bigger head, short arrowhead so there is less empty white below the face
const short = ("M262,540 L262,430 C262,262 376,170 512,170 C648,170 762,262 762,430 L762,540 "
  + "L856,500 L790,610 L512,800 L234,610 L168,500 Z");
out("r6-32-download-big-head", red_bg() + SMALL_BURST + `
<g transform="translate(512 520) rotate(-10) scale(0.92) translate(-512 -486)">
<path d="${short}" fill="#fff"/>${tri_eyes(512, 410, 1.12, "#000")}
</g>`);

// keyhole (round 5's 14/15) with open triangle eyes; 33 also gets a bigger black shadow
const R = 230, NECK = 160, LENGTH = 430, FLARE = 210, TEETH = 3, DEPTH = 60, TILT = -6;
const ny = Math.sqrt(R * R - NECK * NECK);
let HOLE = `M${f(512 - NECK)},${f(ny)} A${R},${R} 0 1 1 ${f(512 + NECK)},${f(ny)} L${f(512 + FLARE)},${LENGTH} `;
const seg = 2 * FLARE / TEETH;
for (let i = 0; i < TEETH; i++) {
  const x = 512 + FLARE - seg * i;
  HOLE += `L${f(x - seg / 2)},${f(LENGTH - DEPTH)} L${f(x - seg)},${f(LENGTH + (i % 2 ? DEPTH * 0.15 : 0))} `;
}
HOLE += "Z";
const S = 620 / (LENGTH + R);
const PLACE = `translate(492 462) rotate(${TILT}) scale(${f(S)}) translate(-512 0)`;   // centred as in round 5


function keyhole(name: string, body: string, cut: string, eye: string, shadow_px: number): void {
  out(name, red_bg() + `
<g transform="${PLACE}">
  <path d="${HOLE}" fill="${cut}" stroke="${cut}" stroke-width="${f(shadow_px * 2 / S)}" stroke-linejoin="miter" stroke-miterlimit="1.6" transform="translate(${f(shadow_px / S)} ${f(shadow_px / S)})"/>
  <path d="${HOLE}" fill="${body}"/>
  ${tri_eyes(512, 4, 0.86, eye)}
</g>`);
}


keyhole("r6-33-keyhole-white", "#fff", "#000", "#000", 26);
keyhole("r6-34-keyhole-black", "#000", "#fff", "#fff", 18);
// 35: the flame-shaped eyes (from 28) on the white keyhole ghost
const k = 0.86;
const flame_eyes = (`<path d="${FLAME_EYE_L}" fill="#000" transform="translate(${f(512 - 112 * k)} 8) scale(${k}) translate(-392 -440)"/>`
  + `<path d="${FLAME_EYE_R}" fill="#000" transform="translate(${f(512 + 112 * k)} 8) scale(${k}) translate(-636 -440)"/>`);
out("r6-35-keyhole-flame-eyes", red_bg() + `
<g transform="${PLACE}">
  <path d="${HOLE}" fill="#000" stroke="#000" stroke-width="${f(52 / S)}" stroke-linejoin="miter" stroke-miterlimit="1.6" transform="translate(${f(26 / S)} ${f(26 / S)})"/>
  <path d="${HOLE}" fill="#fff"/>${flame_eyes}
</g>`);