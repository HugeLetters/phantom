import { Random, rot, poly, GHOST, MASK3, MASK3_EYE_L, MASK3_EYE_R, halftone, RED, stars, write, svg, icon_sizes } from "./lib";

// 02c's red card + white ghost, with the card's empty space filled
const rnd = new Random(11);
const x0 = 512 - 250, x1 = 512 + 250, y0 = 512 - 300, y1 = 512 + 320;
let card: [number, number][] = [[x0, y0], [x1 - 80, y0], [x1, y0 + 80], [x1, y1]];
const n = 13;
for (let i = 1; i < n; i++) {
  const x = x1 - (x1 - x0) * i / n;
  card.push([x, y1 + (i % 2 ? rnd.uniform(-22, -4) : rnd.uniform(4, 16))]);
}
card.push([x0, y1 - 10]);
card = rot(card, -12);


function ghost(at: string, scale: number): string {
  return `
<g transform="${at} rotate(8) scale(${scale}) translate(-548 -524)">
  <path d="${GHOST}" fill="#000" transform="translate(20 20)"/>
  <path d="${GHOST}" fill="#fff"/>
  ${poly(MASK3, { fill: "#000", stroke: "#fff", stroke_width: 22, stroke_linejoin: "miter", stroke_miterlimit: 3, paint_order: "stroke" })}
  ${poly(MASK3_EYE_L, { fill: "#fff" })}${poly(MASK3_EYE_R, { fill: "#fff" })}
</g>`;
}


function icon(name: string, card_fill: string, ghost_: string): void {
  const body = `
<rect x="0" y="0" width="1024" height="1024" fill="#0d0d0d"/>
${halftone(900, 900, 15, 700, { step: 30, color: "#3a3a3a" })}
${halftone(110, 120, 11, 420, { step: 30, color: "#3a3a3a" })}
<g transform="translate(500 500) scale(0.84) translate(-512 -512)">
  ${poly(card.map(([x, y]) => [x + 22, y + 22] as [number, number]), { fill: "#fff" })}
  ${poly(card, { fill: RED })}
  <clipPath id="cc">${poly(card, {})}</clipPath>
  <g clip-path="url(#cc)">${card_fill}</g>
</g>
${ghost_}
`;
  write(name, svg(body), [1024, 64, 32]);
  icon_sizes(name);
}


// bigger ghost, centred on the card and spilling past its edges
icon("02d-card-big-ghost", "", ghost("translate(556 468)", 0.8));
// card printed with a tonal star pattern, ghost breaking out at the top right as in 02c
icon("02e-card-star-print", stars(470, 640, 5, 900, 80, [RED, "#a8000c"], { phase: -Math.PI / 2 - 0.2 }),
     ghost("translate(560 440)", 0.74));