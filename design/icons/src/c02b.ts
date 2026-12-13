import { Random, rot, halftone, poly, RED, GHOST, MASK, MASK_EYE_L, MASK_EYE_R, svg, write, icon_sizes } from "./lib";
import type { Pt } from "./lib";

const rnd = new Random(11);
// card: tilted, top-right corner clipped, bottom edge torn
const x0 = 512 - 250, x1 = 512 + 250, y0 = 512 - 330, y1 = 512 + 320;
let card: Pt[] = [[x0, y0], [x1 - 80, y0], [x1, y0 + 80], [x1, y1]];
const n = 15;
for (let i = 1; i < n; i++) {
  const x = x1 - (x1 - x0) * i / n;
  card.push([x, y1 + (i % 2 ? rnd.uniform(-22, -4) : rnd.uniform(4, 16))]);
}
card.push([x0, y1 - 10]);
card = rot(card, -12);

const body = `
<rect x="0" y="0" width="1024" height="1024" fill="#0d0d0d"/>
${halftone(900, 900, 15, 700, { step: 30, color: RED })}
${poly([[80, 640], [1000, 330], [1000, 520], [80, 830]], { fill: RED })}
<g transform="translate(512 520) scale(0.9) translate(-512 -512)">
  ${poly(card.map(([x, y]) => [x + 20, y + 20] as Pt), { fill: RED })}
  ${poly(card, { fill: "#fff" })}
  <g transform="rotate(-12 512 512) translate(512 528) scale(0.74) translate(-548 -524) rotate(-6 512 512)">
    <path d="${GHOST}" fill="#000"/>
    ${poly(MASK, { fill: RED, stroke: "#000", stroke_width: 26, stroke_linejoin: "miter", paint_order: "stroke" })}
    ${poly(MASK_EYE_L, { fill: "#fff" })}${poly(MASK_EYE_R, { fill: "#fff" })}
  </g>
</g>
`;
write("02b-calling-card-ghost", svg(body), [1024, 64, 32]);
icon_sizes("02b-calling-card-ghost");