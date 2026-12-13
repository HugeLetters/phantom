import { mirror, poly, burst, halftone, RED, svg, write, icon_sizes } from "./lib";
import type { Pt } from "./lib";

// 04d iterated: smaller burst, tilted ghost, angular but calm eyes, something in the arrowhead
const eyeL: Pt[] = [[350, 404], [486, 414], [474, 452], [366, 448]];
const eyeR = mirror(eyeL);


function zig(a: Pt, b: Pt, teeth: number, depth: number): Pt[] {
  // Points from a to b with `teeth` notches cut inward (perpendicular, towards the body).
  const [ax, ay] = a;
  const [bx, by] = b;
  const L = Math.hypot(bx - ax, by - ay);
  const nx = -(by - ay) / L;
  const ny = (bx - ax) / L;
  const out: Pt[] = [];
  for (let i = 1; i < teeth * 2; i++) {
    const t = i / (teeth * 2);
    const d = i % 2 ? depth : 0;
    out.push([ax + (bx - ax) * t + nx * d, ay + (by - ay) * t + ny * d]);
  }
  return out;
}


const ragged: Pt[] = ([[292, 560], [292, 420]] as Pt[])
  .concat(
    Array.from({ length: 23 }, (_, k) => (k + 1) * Math.PI / 24).map(
      (a): Pt => [292 + 220 * (1 - Math.cos(a)), 420 - 224 * Math.sin(a)]
    )
  )
  .concat([[732, 420], [732, 560], [836, 520], [776, 620]] as Pt[])
  .concat(zig([776, 620], [512, 856], 3, 46))
  .concat([[512, 856]] as Pt[])
  .concat(zig([512, 856], [248, 620], 3, 46))
  .concat([[248, 620], [188, 520]] as Pt[]);
const plain = "M292,560 L292,420 C292,282 390,196 512,196 C634,196 732,282 732,420 L732,560 " +
  "L836,520 L776,620 L512,856 L248,620 L188,520 Z";
const SMALL_BURST = poly(burst(512, 540, 12, 330, 262, 0.16, 3, 0.2), { fill: "#000" });


function icon(name: string, ghost: string, extra: string = ""): void {
  const body = `
<rect x="0" y="0" width="1024" height="1024" fill="${RED}"/>
${halftone(120, 930, 13, 640, { step: 30 })}
${halftone(920, 100, 10, 420, { step: 30 })}
${SMALL_BURST}
<g transform="translate(512 526) rotate(-10) scale(0.9) translate(-512 -526)">
${ghost}
${poly(eyeL, { fill: "#000" })}${poly(eyeR, { fill: "#000" })}
${extra}
</g>
`;
  write(name, svg(body), [1024, 64, 32]);
  icon_sizes(name);
}


const shade = '<clipPath id="ac"><path d="' + plain + '"/></clipPath>' +
  `<g clip-path="url(#ac)">${poly([[512, 560], [900, 400], [900, 900], [512, 900]], { fill: "#c9c9c9" })}</g>`;
icon("04g-download-ghost-shaded", `<path d="${plain}" fill="#fff"/>` + shade);