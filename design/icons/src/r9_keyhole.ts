import { f, poly, halftone, svg, write, icon_sizes, RED, MASK7_EYE_L, MASK7_EYE_R } from "./lib";

// Round 9, keyhole ghost (63-64): 53's eye positions without the mask, each eye enlarged about its own centre,
// because the mask's black surround made 53's holes look bigger than bare eyes of the same size (52, 61)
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
const MASK_T = "translate(0 -420) translate(512 440) scale(1.02) translate(-514 -440)";


function big(eye: [number, number][], k: number): [number, number][] {
  let sx = 0, sy = 0;
  for (const p of eye) {
    sx += p[0];
    sy += p[1];
  }
  const cx = sx / 3;
  const cy = sy / 3;
  return eye.map(([x, y]) => [cx + (x - cx) * k, cy + (y - cy) * k] as [number, number]);
}


function icon(name: string, body: string, cut: string, eye: string, shadow_px: number, k: number = 1.4): void {
  const eyes = `<g transform="${MASK_T}">${poly(big(MASK7_EYE_L, k), { fill: eye })}${poly(big(MASK7_EYE_R, k), { fill: eye })}</g>`;
  const content = `<rect x="0" y="0" width="1024" height="1024" fill="${RED}"/>`
    + halftone(120, 920, 14, 600, { step: 30 }) + halftone(920, 110, 12, 480, { step: 30 }) + `
<g transform="${PLACE}">
  <path d="${HOLE}" fill="${cut}" stroke="${cut}" stroke-width="${f(shadow_px * 2 / S)}" stroke-linejoin="miter" stroke-miterlimit="1.6" transform="translate(${f(shadow_px / S)} ${f(shadow_px / S)})"/>
  <path d="${HOLE}" fill="${body}"/>${eyes}
</g>`;
  write(name, svg(content), [1024, 64, 32]);
  icon_sizes(name);
}


icon("r9-63-keyhole-bigger-eyes", "#fff", "#000", "#000", 26);
icon("r9-64-keyhole-bigger-eyes-black", "#000", "#fff", "#fff", 18);