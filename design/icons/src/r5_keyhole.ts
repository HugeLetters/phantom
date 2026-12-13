import { CALM_EYE_L, RED, burst, f, halftone, icon_sizes, mirror, poly, svg, write } from "./lib";
import type { Pt } from "./lib";

// Round 5, keyhole ghost (from 08g/08h/08i): angular eyes, color swap, reworked burst
const R = 230, NECK = 160, LENGTH = 430, FLARE = 210, TEETH = 3, DEPTH = 60, TILT = -6;

function keyhole(): string {
  const ny = Math.sqrt(R * R - NECK * NECK);
  let d = `M${f(512 - NECK)},${f(ny)} A${R},${R} 0 1 1 ${f(512 + NECK)},${f(ny)} L${f(512 + FLARE)},${LENGTH} `;
  const seg = 2 * FLARE / TEETH;
  for (let i = 0; i < TEETH; i++) {
    const x = 512 + FLARE - seg * i;
    d += `L${f(x - seg / 2)},${f(LENGTH - DEPTH)} L${f(x - seg)},${f(LENGTH + (i % 2 ? DEPTH * 0.15 : 0))} `;
  }
  return d + "Z";
}

function angular_eyes(k = 1.25): [Pt[], Pt[]] {
  // CALM_EYE_L re-centred on the head (head centre is 512,0 here) and scaled.
  const s = R / 180 * k * 0.62;
  const L: Pt[] = CALM_EYE_L.map(([x, y]) => [512 + (x - 512) * s, (y - 430) * s + R * 0.06] as Pt);
  return [L, mirror(L)];
}

function centred(height = 620): [string, number] {
  const s = height / (LENGTH + R);
  const ny = Math.sqrt(R * R - NECK * NECK);
  const a0 = Math.atan2(ny, -NECK);
  const pts_: Pt[] = [];
  for (let t = 0; t < 61; t++) {
    pts_.push([
      512 + R * Math.cos(a0 + t * (2 * Math.PI - 2 * (a0 - Math.PI / 2)) / 60),
      R * Math.sin(a0 + t * (2 * Math.PI - 2 * (a0 - Math.PI / 2)) / 60),
    ]);
  }
  pts_.push([512 + FLARE, LENGTH]);
  pts_.push([512 - FLARE, LENGTH]);
  const a = TILT * Math.PI / 180;
  const rp: Pt[] = pts_.map(([x, y]) => [
    (x - 512) * Math.cos(a) - y * Math.sin(a),
    (x - 512) * Math.sin(a) + y * Math.cos(a),
  ] as Pt);
  const xs = rp.map((p) => p[0] * s);
  const ys = rp.map((p) => p[1] * s);
  const cx = (Math.min(...xs) + Math.max(...xs)) / 2 + 8;
  const cy = (Math.min(...ys) + Math.max(...ys)) / 2 + 8;
  return [`translate(${f(512 - cx)} ${f(512 - cy)}) rotate(${TILT}) scale(${f(s)}) translate(-512 0)`, s];
}

const HOLE = keyhole();
const [EL, ER] = angular_eyes();

function icon(name: string, body = "#000", cut = "#fff", eye = "#fff", burst_ = ""): void {
  const [t, s] = centred();
  const content = `
<rect x="0" y="0" width="1024" height="1024" fill="${RED}"/>
${halftone(120, 920, 14, 600, { step: 30 })}
${halftone(920, 110, 12, 480, { step: 30 })}
${burst_}
<g transform="${t}">
  <path d="${HOLE}" fill="${cut}" stroke="${cut}" stroke-width="${f(36 / s)}" stroke-linejoin="miter" stroke-miterlimit="1.6" transform="translate(${f(16 / s)} ${f(16 / s)})"/>
  <path d="${HOLE}" fill="${body}"/>
  ${poly(EL, { fill: eye })}${poly(ER, { fill: eye })}
</g>
`;
  write(name, svg(content), [1024, 64, 32]);
  icon_sizes(name);
}

icon("r5-14-keyhole");
icon("r5-15-keyhole-white", "#fff", "#000", "#000");
// the burst centred on the whole figure, regular points, no extra outline ring; ghost white so it doesn't merge
icon("r5-16-white-burst", "#fff", "#000", "#000",
  poly(burst(512, 500, 14, 345, 292, 0.06, 3, 0.1), { fill: "#000" }));