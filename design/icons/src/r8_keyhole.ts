import { RED, MASK7, MASK7_EYE_L, MASK7_EYE_R, f, poly, mirror, halftone, svg, write, icon_sizes } from "./lib";

// Round 8, keyhole ghost (61-62): helpers copied from r7_keyhole.py; mask-sized eyes without the mask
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
const PLACE = `translate(492 462) rotate(${TILT}) scale(${f(S)}) translate(-512 0)`;


function tri_eyes(cy: number, s: number, color: string): string {
  const L: [number, number][] = MASK7_EYE_L.map(([x, y]) => [512 + (x - 514) * s, cy + (y - 446) * s] as [number, number]);
  return poly(L, { fill: color }) + poly(mirror(L, 512), { fill: color });
}


function mask_on_head(outline: string): string {
  // MASK7 is drawn for the 01 ghost's head (centre about 514,430); move it onto this head (512,0)
  return (`<g transform="translate(0 -420) translate(512 440) scale(1.02) translate(-514 -440)">`
    + poly(MASK7, { fill: "#000", stroke: outline, stroke_width: 22, stroke_linejoin: "miter", stroke_miterlimit: 3, paint_order: "stroke" })
    + poly(MASK7_EYE_L, { fill: "#fff" }) + poly(MASK7_EYE_R, { fill: "#fff" }) + "</g>");
}


function icon(name: string, body: string, cut: string, face: string, shadow_px: number = 26): void {
  const content = (`<rect x="0" y="0" width="1024" height="1024" fill="${RED}"/>`
    + halftone(120, 920, 14, 600, { step: 30 }) + halftone(920, 110, 12, 480, { step: 30 }) + `
<g transform="${PLACE}">
  <path d="${HOLE}" fill="${cut}" stroke="${cut}" stroke-width="${f(shadow_px * 2 / S)}" stroke-linejoin="miter" stroke-miterlimit="1.6" transform="translate(${f(shadow_px / S)} ${f(shadow_px / S)})"/>
  <path d="${HOLE}" fill="${body}"/>${face}
</g>`);
  write(name, svg(content), [1024, 64, 32]);
  icon_sizes(name);
}



// 61: exactly 53's eye holes (MASK7's, same transform), without the mask band
const MASK_T = "translate(0 -420) translate(512 440) scale(1.02) translate(-514 -440)";
icon("r8-61-keyhole-mask-eyes", "#fff", "#000",
  `<g transform="${MASK_T}">${poly(MASK7_EYE_L, { fill: "#000" })}${poly(MASK7_EYE_R, { fill: "#000" })}</g>`);
// 62: each half of the mask becomes one big angular eye, shrunk to fit inside the head
const LENS_L: [number, number][] = [[470, 400], [214, 344], [312, 473], [435, 507], [482, 470]];
const lenses = (`<g transform="translate(0 -420) translate(512 440) scale(0.74) translate(-514 -440)">`
  + `${poly(LENS_L, { fill: "#000" })}${poly(mirror(LENS_L, 514), { fill: "#000" })}</g>`);
icon("r8-62-keyhole-lens-eyes", "#fff", "#000", lenses);