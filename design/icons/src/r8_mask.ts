import { burst, poly, mirror, mirror_path, GHOST, MASK7, FLAME_TONGUES_L, FLAME_BASE_L, stars, RED, write, svg, icon_sizes } from "./lib";
import type { Pt } from "./lib";

// Round 8, burning eyes (59-61): flames in the band-flame style coming out of MASK7's eyes, on 46's scene


function burning_eyes(tongues: Pt[][] | null = null, escape: Pt[][] | null = null): string {
  // Flame eyes built from tongues (lib.tongue), clipped to the mask so the band stays black around them;
  // optional `escape` tongues break free past the wing tips, outlined in black.
  tongues = tongues && tongues.length ? tongues : FLAME_TONGUES_L;
  let inner = "";
  for (const side of ["L", "R"]) {
    const mp = side === "L" ? (p: Pt[]) => p : (p: Pt[]) => mirror(p, 514);
    const md = side === "L" ? (d: string) => d : mirror_path;
    inner += `<path d="${md(FLAME_BASE_L)}" fill="#fff"/>` + tongues.map((t) => poly(mp(t), { fill: "#fff" })).join("");
  }
  let out = `<clipPath id="mclip">${poly(MASK7)}</clipPath><g clip-path="url(#mclip)">${inner}</g>`;
  for (const side of ["L", "R"]) {
    const mp = side === "L" ? (p: Pt[]) => p : (p: Pt[]) => mirror(p, 514);
    out += (escape || [])
      .map((t) => poly(mp(t), { fill: "#fff", stroke: "#000", stroke_width: 8, stroke_linejoin: "round", paint_order: "stroke" }))
      .join("");
  }
  return out;
}


function figure(eyes: string): string {
  return `
<g transform="rotate(-9 512 512)">
  <path d="${GHOST}" fill="#fff"/>
  ${poly(MASK7, { fill: "#000", stroke: "#fff", stroke_width: 22, stroke_linejoin: "miter", stroke_miterlimit: 3, paint_order: "stroke" })}
  ${eyes}
</g>`;
}


const BURST = poly(burst(512, 512, 13, 375, 285, 0.18, 3, 0.2), { fill: "#000" });
const STARS = stars(512, 560, 5, 1150, 95, [RED, "#a8000c"], { phase: -Math.PI / 2 - 0.12 });


function icon(name: string, body: string): void {
  write(name, svg(`<rect x="0" y="0" width="1024" height="1024" fill="${RED}"/>` + body), [1024, 64, 32]);
  icon_sizes(name);
}


icon("r8-59-burning-eyes", STARS + BURST + figure(burning_eyes()));