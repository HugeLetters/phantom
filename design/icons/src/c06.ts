import { f, poly, RED, svg, write, preview } from "./lib";

const cx = 512, top = 200, r = 210;
let outline: [number, number][] = [];
for (let i = 0; i < 7; i++) {  // dome, left -> right
  const a = Math.PI + Math.PI * i / 6;
  outline.push([cx + r * Math.cos(a), top + r + r * Math.sin(a)]);
}
outline.push([cx + r + 10, 610]);
const hem: [number, number][] = [[cx + r + 50, 820], [cx + 110, 720], [cx, 830], [cx - 110, 720], [cx - r - 50, 820]];
outline = outline.concat(hem, [[cx - r - 10, 610]]);
const eyes: [number, number][] = [[cx - 88, 440], [cx + 88, 440]];
const core: [number, number] = [cx, 590];
const nodes: [number, number][] = [...outline, ...eyes, core];
const N = outline.length;
const edges: [number, number][] = [];
for (let i = 0; i < N; i++) edges.push([i, (i + 1) % N]);
const E1 = N, E2 = N + 1, C = N + 2;
edges.push([E1, 1], [E1, 0], [E2, 5], [E2, 6], [E1, 3], [E2, 3],
  [E1, C], [E2, C], [C, 9], [C, 11]);

const lines = edges.map(([a, b]) => `<line x1="${f(nodes[a][0])}" y1="${f(nodes[a][1])}" x2="${f(nodes[b][0])}" y2="${f(nodes[b][1])}"/>`).join("");
const dots = [...outline, core].map(([x, y]) => `<circle cx="${f(x)}" cy="${f(y)}" r="30"/>`).join("");
const pupils = eyes.map(([x, y]) => `<circle cx="${f(x + 12)}" cy="${f(y + 6)}" r="20"/>`).join("");
function almond(x: number, y: number, side: number): string {
  const k = side;  // -1 left eye, +1 right eye; inner corner low and pointed
  return (`<path d="M${f(x - 76 * k)},${f(y - 46)} L${f(x + 70 * k)},${f(y + 8)} ` +
    `C${f(x + 40 * k)},${f(y + 66)} ${f(x - 60 * k)},${f(y + 56)} ${f(x - 76 * k)},${f(y - 46)} Z"/>`);
}
const almonds = almond(eyes[0][0], eyes[0][1], 1) + almond(eyes[1][0], eyes[1][1], -1);
const eyedots = eyes.map(([x, y]) => `<circle cx="${f(x)}" cy="${f(y)}" r="50"/>`).join("");

const defs = '<filter id="glow" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="18"/></filter>';
const art = `
<g stroke-linecap="round">
  ${poly(outline, { fill: RED, opacity: "0.4" })}
  <g stroke="#ff2a4d" stroke-width="18">${lines}</g>
  <g fill="#fff">${dots}</g>
  <g fill="#fff">${almonds}</g>
</g>`;
const body = `
<rect x="0" y="0" width="1024" height="1024" fill="#0b0508"/>
<circle cx="512" cy="540" r="420" fill="#3a0010" opacity="0.6" filter="url(#glow)"/>
<g transform="translate(512 530) scale(0.8) translate(-512 -512)">
<g filter="url(#glow)" opacity="0.9">${art}</g>
${art}
</g>
`;
write("06-swarm-ghost", svg(body, defs), [1024, 64, 32]);
preview("06-swarm-ghost");