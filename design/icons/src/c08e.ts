import { RED, burst, f, halftone, icon_sizes, poly, svg, write } from "./lib";

function keyhole(r: number, neck: number, length: number, flare: number, teeth: number, depth: number): string {
  /** Keyhole ghost centred on x=512 with the head circle at y=0 (same construction as c08b.ts). */
  const ny = Math.sqrt(r * r - neck * neck);
  let d = `M${f(512 - neck)},${f(ny)} A${f(r)},${f(r)} 0 1 1 ${f(512 + neck)},${f(ny)} L${f(512 + flare)},${f(length)} `;
  const seg = (2 * flare) / teeth;
  for (let i = 0; i < teeth; i++) {
    const x = 512 + flare - seg * i;
    d += `L${f(x - seg / 2)},${f(length - depth)} L${f(x - seg)},${f(length + (i % 2 ? depth * 0.15 : 0))} `;
  }
  return d + "Z";
}

function calm_eyes(r: number, k: number = 1.0): [string, string] {
  /** Nearly level top lid, rounded bottom (the 04d eyes), scaled to the head. */
  const s = (r / 180) * k;
  const eye = (sign: number): string => {
    const p = (x: number, y: number) => `${f(512 + sign * x * s)},${f(y * s)}`;
    return `M${p(-112, -18)} L${p(-14, -4)} Q${p(-20, 40)} ${p(-62, 40)} Q${p(-104, 36)} ${p(-112, -18)} Z`;
  };
  return [eye(1), eye(-1)];
}

function icon(
  name: string,
  neck: number,
  with_burst: boolean,
  r: number = 230,
  length: number = 430,
  flare: number = 210,
  teeth: number = 3,
  depth: number = 60,
  height: number = 620,
): void {
  const hole = keyhole(r, neck, length, flare, teeth, depth);
  const [eL, eR] = calm_eyes(r, 1.15);
  const s = height / (length + r);
  const cy = (length - r) / 2;
  const burst_ = with_burst ? poly(burst(512, 520, 13, 400, 300, 0.18, 3, 0.2), { fill: "#000" }) : "";
  const body = `
<rect x="0" y="0" width="1024" height="1024" fill="${RED}"/>
${halftone(120, 920, 14, 600, { step: 30 })}
${halftone(920, 110, 12, 480, { step: 30 })}
${burst_}
<g transform="translate(512 520) rotate(-6) scale(${f(s)}) translate(-512 ${f(-cy)})">
  ${with_burst ? `<path d="${hole}" fill="#fff" stroke="#fff" stroke-width="${f(44 / s)}" stroke-linejoin="round"/>` : ""}
  <path d="${hole}" fill="#fff" stroke="#fff" stroke-width="${f(36 / s)}" stroke-linejoin="miter" stroke-miterlimit="1.6" transform="translate(${f(16 / s)} ${f(16 / s)})"/>
  <path d="${hole}" fill="#000"/>
  <path d="${eL}" fill="#fff"/><path d="${eR}" fill="#fff"/>
</g>
`;
  write(name, svg(body), [1024, 64, 32]);
  icon_sizes(name);
}

icon("08e-bighead-wide-neck", 160, false);
icon("08f-bighead-wide-neck-burst", 160, true);