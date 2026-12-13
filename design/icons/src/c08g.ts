import { RED, burst, f, halftone, icon_sizes, poly, svg, write } from "./lib";

// 08e iterated: centred on its real bounding box; smaller burst with a thinner outline; color swap
const [R, NECK, LENGTH, FLARE, TEETH, DEPTH] = [230, 160, 430, 210, 3, 60];
const TILT = -6;

function outline_points(): [number, number][] {
  // Points on the keyhole outline (head circle + body polygon) in local coordinates.
  const ny = Math.sqrt(R * R - NECK * NECK);
  const a0 = Math.atan2(ny, -NECK);
  const pts_: [number, number][] = [];
  for (let t = 0; t < 61; t++) {
    pts_.push([
      512 + R * Math.cos(a0 + (t * (2 * Math.PI - 2 * (a0 - Math.PI / 2))) / 60),
      R * Math.sin(a0 + (t * (2 * Math.PI - 2 * (a0 - Math.PI / 2))) / 60),
    ]);
  }
  return [...pts_, [512 + FLARE, LENGTH + DEPTH * 0.15], [512 - FLARE, LENGTH + DEPTH * 0.15]];
}

function keyhole(): string {
  const ny = Math.sqrt(R * R - NECK * NECK);
  let d = `M${f(512 - NECK)},${f(ny)} A${R},${R} 0 1 1 ${f(512 + NECK)},${f(ny)} L${f(512 + FLARE)},${LENGTH} `;
  const seg = (2 * FLARE) / TEETH;
  for (let i = 0; i < TEETH; i++) {
    const x = 512 + FLARE - seg * i;
    d += `L${f(x - seg / 2)},${f(LENGTH - DEPTH)} L${f(x - seg)},${f(LENGTH + (i % 2 ? DEPTH * 0.15 : 0))} `;
  }
  return d + "Z";
}

function eyes(k: number = 1.15): [string, string] {
  const s = (R / 180) * k;
  const eye = (sign: number): string => {
    const p = (x: number, y: number) => `${f(512 + sign * x * s)},${f(y * s)}`;
    return `M${p(-112, -18)} L${p(-14, -4)} Q${p(-20, 40)} ${p(-62, 40)} Q${p(-104, 36)} ${p(-112, -18)} Z`;
  };
  return [eye(1), eye(-1)];
}

function centred(height: number = 620): [string, number] {
  // Transform that scales the figure to `height` and centres its rotated bounding box (with the cut-out offset).
  const s = height / (LENGTH + R);
  const a = (TILT * Math.PI) / 180;
  const pts_ = outline_points().map(([x, y]) => [
    (x - 512) * Math.cos(a) - y * Math.sin(a),
    (x - 512) * Math.sin(a) + y * Math.cos(a),
  ]);
  const xs = pts_.map((p) => p[0] * s);
  const ys = pts_.map((p) => p[1] * s);
  const cx = (Math.min(...xs) + Math.max(...xs)) / 2 + 8;
  const cy = (Math.min(...ys) + Math.max(...ys)) / 2 + 8;
  return [`translate(${f(512 - cx)} ${f(512 - cy)}) rotate(${TILT}) scale(${f(s)}) translate(-512 0)`, s];
}

const HOLE = keyhole();
const [EL, ER] = eyes();

function icon(
  name: string,
  burst_r: number | null = null,
  body: string = "#000",
  cut: string = "#fff",
  eye: string = "#fff",
  outline: number = 0,
  height: number = 620,
): void {
  const [t, s] = centred(height);
  const burst_ = burst_r
    ? poly(burst(512, 470, 13, burst_r, burst_r * 0.78, 0.16, 3, 0.2), { fill: "#000" })
    : "";
  const ring = outline
    ? `<path d="${HOLE}" fill="${cut}" stroke="${cut}" stroke-width="${f(outline / s)}" stroke-linejoin="round"/>`
    : "";
  const body_ = `
<rect x="0" y="0" width="1024" height="1024" fill="${RED}"/>
${halftone(120, 920, 14, 600, { step: 30 })}
${halftone(920, 110, 12, 480, { step: 30 })}
${burst_}
<g transform="${t}">
  ${ring}
  <path d="${HOLE}" fill="${cut}" stroke="${cut}" stroke-width="${f(36 / s)}" stroke-linejoin="miter" stroke-miterlimit="1.6" transform="translate(${f(16 / s)} ${f(16 / s)})"/>
  <path d="${HOLE}" fill="${body}"/>
  <path d="${EL}" fill="${eye}"/><path d="${ER}" fill="${eye}"/>
</g>
`;
  write(name, svg(body_), [1024, 64, 32]);
  icon_sizes(name);
}

icon("08g-bighead-centred");
icon("08h-bighead-small-burst", 365, "#000", "#fff", "#fff", 24);
icon("08i-bighead-white-burst", 365, "#fff", "#000", "#000");