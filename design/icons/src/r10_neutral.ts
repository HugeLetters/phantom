import { f, svg, write, icon_sizes } from "./lib";

// Round 10 (65-67): default icon for the neutral rune-kit look (Kit::neutral, dark: #0a0a0a ground, #ededed
// ink). A plain arcade-style ghost: round dome, straight sides, a hem of three rounded scallops, two dark
// oval eyes. Deliberately not Pac-Man's: monochrome, no zigzag hem, no white eyes with pupils.
const BG_TOP = "#2a2a2c", BG_BOTTOM = "#0a0a0a", INK = "#ededed";
const CX = 512, TOP = 214, R = 236, SIDE_BOTTOM = 700, HEM = 790;

function ghost_path(ctrl: number = SIDE_BOTTOM - 10): string {
  // `ctrl` is the y of each scallop's quadratic control point; the arch rises halfway to it
  // (the default gives a 50 px rise; closer to HEM gives a shallower hem).
  const L = CX - R, Rx = CX + R;
  let d = `M${L},${TOP + R} A${R},${R} 0 0 1 ${Rx},${TOP + R} L${Rx},${HEM} `;
  const w = 2 * R / 3;
  for (let i = 0; i < 3; i++) {          // three scallops, right to left, each a half-circle bulging upward
    const x1 = Rx - w * (i + 1);
    d += `Q${f(Rx - w * i - w / 2)},${ctrl} ${f(x1)},${HEM} `;
  }
  return d + "Z";
}

const GHOST_N = ghost_path();
const EYES = `<ellipse cx="${CX - 86}" cy="430" rx="36" ry="52" fill="${BG_BOTTOM}"/>` +
  `<ellipse cx="${CX + 86}" cy="430" rx="36" ry="52" fill="${BG_BOTTOM}"/>`;
const DEFS = `
<linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${BG_TOP}"/><stop offset="1" stop-color="${BG_BOTTOM}"/></linearGradient>
<radialGradient id="glow" cx="0.5" cy="0.46" r="0.55"><stop offset="0" stop-color="#3a3a3d"/><stop offset="1" stop-color="${BG_BOTTOM}"/></radialGradient>
<linearGradient id="body" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#c9c9cc"/></linearGradient>
<filter id="soft" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="22"/></filter>
`;
const EDGE = '<rect x="101" y="101" width="822" height="822" rx="184" fill="none" stroke="#ffffff" stroke-opacity="0.10" stroke-width="2"/>';


function out(name: string, body: string): void {
  write(name, svg(body, DEFS).replaceAll("</svg>", () => EDGE + "</svg>"), [1024, 64, 32]);
  icon_sizes(name);
}


out("r10-65-neutral-flat", `<rect width="1024" height="1024" fill="url(#bg)"/><path d="${GHOST_N}" fill="${INK}"/>${EYES}`);
out("r10-66-neutral-lit", `<rect width="1024" height="1024" fill="url(#glow)"/>
<ellipse cx="${CX}" cy="${HEM + 30}" rx="200" ry="26" fill="#000" opacity="0.55" filter="url(#soft)"/>
<path d="${GHOST_N}" fill="url(#body)"/>${EYES}`);
out("r10-67-neutral-outline", `<rect width="1024" height="1024" fill="url(#bg)"/>
<path d="${GHOST_N}" fill="none" stroke="${INK}" stroke-width="40" stroke-linejoin="round"/>
${EYES.replaceAll(`fill="${BG_BOTTOM}"`, `fill="${INK}"`)}`);

// 68: 65 with round eyes
const ROUND_EYES = `<circle cx="${CX - 86}" cy="436" r="44" fill="${BG_BOTTOM}"/>` +
  `<circle cx="${CX + 86}" cy="436" r="44" fill="${BG_BOTTOM}"/>`;
out("r10-68-neutral-round-eyes", `<rect width="1024" height="1024" fill="url(#bg)"/><path d="${GHOST_N}" fill="${INK}"/>${ROUND_EYES}`);

// 69: 68 with rounded bottom corners and hem points, like 67's outline: the ghost is traced with a thick
// same-color stroke with round joins, scaled down a touch so the extra stroke width doesn't grow it
const SOFT = `<g transform="translate(${CX} 500) scale(0.955) translate(-${CX} -500)">` +
  `<path d="${GHOST_N}" fill="${INK}" stroke="${INK}" stroke-width="40" stroke-linejoin="round"/></g>`;
out("r10-69-neutral-soft", `<rect width="1024" height="1024" fill="url(#bg)"/>${SOFT}${ROUND_EYES}`);

// 70: 69 with 65's oval eyes
out("r10-70-neutral-soft-oval", `<rect width="1024" height="1024" fill="url(#bg)"/>${SOFT}${EYES}`);


// 71-72: 70 with a shallower hem (scallops rising about 30 px and 18 px instead of 50)
function soft(d: string): string {
  return `<g transform="translate(${CX} 500) scale(0.955) translate(-${CX} -500)">` +
    `<path d="${d}" fill="${INK}" stroke="${INK}" stroke-width="40" stroke-linejoin="round"/></g>`;
}


out("r10-71-neutral-soft-shallow", `<rect width="1024" height="1024" fill="url(#bg)"/>${soft(ghost_path(HEM - 60))}${EYES}`);
out("r10-72-neutral-soft-flatter", `<rect width="1024" height="1024" fill="url(#bg)"/>${soft(ghost_path(HEM - 36))}${EYES}`);
// 73: halfway between 70 and 71 (scallops rise about 40 px)
out("r10-73-neutral-soft-mid", `<rect width="1024" height="1024" fill="url(#bg)"/>${soft(ghost_path(HEM - 80))}${EYES}`);
// 74: halfway between 73 and 71 (scallops rise about 35 px)
out("r10-74-neutral-soft-35", `<rect width="1024" height="1024" fill="url(#bg)"/>${soft(ghost_path(HEM - 70))}${EYES}`);


// 75: 74's amplitude, but the hem is an even wave: the downward points are rounded exactly like the upward
// bumps (cubic half-waves with flat tangents at every crest and trough). No rounding stroke here, since a
// stroke fattens the outward curves and pinches the inward ones; only the two outer corners are rounded.
function wave_ghost(amp: number, waves: number = 3, k: number = 0.182, corner: number = 22): string {
  // k=0.182 gives handles of 0.364 x half-wave, the cubic that best traces a sine.
  const L = CX - R, Rx = CX + R;
  let d = `M${L},${TOP + R} A${R},${R} 0 0 1 ${Rx},${TOP + R} L${Rx},${HEM - corner} Q${Rx},${HEM} ${Rx - corner},${HEM} `;
  const h = 2 * R / waves / 2;                       // half a wave, trough to crest
  let x: number = Rx, y: number = HEM;
  for (let i = 0; i < waves * 2; i++) {
    const ny = i % 2 === 0 ? HEM - amp : HEM;
    const nx = x - h;
    const sx = i === 0 ? x - corner : x;          // first and last half-waves start/end at the corner arcs
    const ex = i === waves * 2 - 1 ? nx + corner : nx;
    d += `C${f(sx - h * k * 2)},${f(y)} ${f(ex + h * k * 2)},${f(ny)} ${f(ex)},${f(ny)} `;
    x = nx; y = ny;
  }
  return d + `Q${L},${HEM} ${L},${HEM - corner} Z`;
}


const GHOST_WAVE = wave_ghost(40);   // a rounded wave reads shallower than cusps, so a touch more than 74's 35
out("r10-75-neutral-wave", `<rect width="1024" height="1024" fill="url(#bg)"/>` +
  `<path d="${GHOST_WAVE}" fill="${INK}"/>${EYES}`);


// 76: every point of the hem rounded with the SAME radius: a zigzag of three hanging lobes (outer corners at
// notch height, so all corners have similar angles), each vertex replaced by a circular fillet of radius rho
function fillet_path(pts: [number, number][], rho: number): string {
  // Closed polygon -> path with every vertex rounded by a circular arc of radius rho.
  const n = pts.length;
  let d = "";
  for (let i = 0; i < n; i++) {
    const A = pts[(i - 1 + n) % n], P = pts[i], B = pts[(i + 1) % n];
    let u1: [number, number] = [A[0] - P[0], A[1] - P[1]];
    let u2: [number, number] = [B[0] - P[0], B[1] - P[1]];
    const l1 = Math.hypot(u1[0], u1[1]), l2 = Math.hypot(u2[0], u2[1]);
    u1 = [u1[0] / l1, u1[1] / l1];
    u2 = [u2[0] / l2, u2[1] / l2];
    const ang = Math.acos(Math.max(-1, Math.min(1, u1[0] * u2[0] + u1[1] * u2[1])));
    let p1: [number, number], p2: [number, number];
    let arc: string;
    if (rho === 0 || ang > 179 * Math.PI / 180) {
      p1 = p2 = P;
      arc = "";
    } else {
      const t = Math.min(rho / Math.tan(ang / 2), l1 * 0.49, l2 * 0.49);
      const r = t * Math.tan(ang / 2);
      p1 = [P[0] + u1[0] * t, P[1] + u1[1] * t];
      p2 = [P[0] + u2[0] * t, P[1] + u2[1] * t];
      const sweep = (u1[0] * u2[1] - u1[1] * u2[0]) < 0 ? 1 : 0;
      arc = `A${f(r)},${f(r)} 0 0 ${sweep} ${f(p2[0])},${f(p2[1])} `;
    }
    d += (i === 0 ? `M${f(p1[0])},${f(p1[1])} ` : `L${f(p1[0])},${f(p1[1])} `) + arc;
  }
  return d + "Z";
}


function even_ghost(amp: number = 50, rho: number = 44, lobes: number = 3): string {
  const L = CX - R, Rx = CX + R;
  const w = 2 * R / lobes;
  const hem: [number, number][] = [];
  for (let i = 0; i < lobes * 2 + 1; i++) {           // right to left: corner/notch, bottom, notch, ... corner
    hem.push([Rx - w / 2 * i, i % 2 === 0 ? HEM - amp : HEM]);
  }
  // dome as a polyline (fine steps, so fillets there are no-ops), then the hem
  const dome: [number, number][] = [];
  for (let k = 48; k >= 0; k--) {
    const a = Math.PI * k / 48;
    dome.push([CX + R * Math.cos(a), TOP + R - R * Math.sin(a)]);
  }
  return fillet_path([...dome, [Rx, HEM - amp] as [number, number], ...hem.slice(1, -1), [L, HEM - amp] as [number, number]], rho);
}


out("r10-76-neutral-even", `<rect width="1024" height="1024" fill="url(#bg)"/><path d="${even_ghost()}" fill="${INK}"/>${EYES}`);
// 77: 76 with a bigger radius, so the fillets meet and the hem is one continuous, evenly rounded wave;
// the zigzag is taller (74 vs 50) because the bigger rounding eats into the wave
out("r10-77-neutral-even-round", `<rect width="1024" height="1024" fill="url(#bg)"/><path d="${even_ghost(74, 68)}" fill="${INK}"/>${EYES}`);