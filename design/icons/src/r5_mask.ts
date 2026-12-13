import { Random, burst, halftone, poly, rot, svg, write, icon_sizes, stars, rings, splatter, splatter2, GHOST, MASK3, MASK3_EYE_SM_L, MASK3_EYE_SM_R, MASK5, MASK5_INLAY_L, MASK5_INLAY_R, RED } from "./lib";

// Round 5, masked-ghost family (new numbering): 01-07 on red, 08 the calling card


function figure(mask: [number, number][], eye_l: [number, number][], eye_r: [number, number][], inlay: string = ""): string {
  return `
<g transform="rotate(-9 512 512)">
  <path d="${GHOST}" fill="#fff"/>
  ${poly(mask, {fill: "#000", stroke: "#fff", stroke_width: 22, stroke_linejoin: "miter", stroke_miterlimit: 3, paint_order: "stroke"})}
  ${inlay}
  ${poly(eye_l, {fill: "#fff"})}${poly(eye_r, {fill: "#fff"})}
</g>`;
}


const BURST = poly(burst(512, 512, 13, 375, 285, 0.18, 3, 0.2), {fill: "#000"});
const DOTS = halftone(130, 920, 14, 640, {step: 30}) + halftone(920, 110, 11, 430, {step: 30});
const FIG = figure(MASK3, MASK3_EYE_SM_L, MASK3_EYE_SM_R);
const STARS = stars(512, 560, 5, 1150, 95, [RED, "#a8000c"], {phase: -Math.PI / 2 - 0.12});
const RINGS = rings(512, 540, 900, 70, [RED, "#a8000c"]) + splatter([[170, 220, 22], [860, 830, 26], [880, 260, 12], [190, 840, 14]], 2);


function icon(name: string, body: string): void {
  write(name, svg(`<rect x="0" y="0" width="1024" height="1024" fill="${RED}"/>` + body), [1024, 64, 32]);
  icon_sizes(name);
}


icon("r5-01-flat-mask", DOTS + BURST + FIG);
icon("r5-02-stars", STARS + BURST + FIG);
icon("r5-03-rings", RINGS + BURST + FIG);
// 01i with more red: bright and dark red stars with black, so black is one band in three
icon("r5-04-stars-black", stars(512, 560, 5, 1150, 95, [RED, "#a8000c", RED, "#000"], {phase: -Math.PI / 2 - 0.12}) + BURST + FIG);
icon("r5-05-splatter", splatter2([[180, 210, 60], [862, 836, 72], [880, 230, 30], [150, 700, 34], [560, 935, 22],
                                  [930, 560, 20]], 8) + BURST + FIG);
icon("r5-06-splatter-big", splatter2([[150, 260, 80], [880, 860, 90], [840, 170, 44], [230, 880, 46], [940, 520, 26],
                                      [520, 120, 20]], 21) + BURST + FIG);
icon("r5-07-flame-mask", DOTS + BURST + figure(MASK5, MASK3_EYE_SM_L, MASK3_EYE_SM_R));
icon("r5-08-flame-inlay", STARS + BURST + figure(MASK5, MASK3_EYE_SM_L, MASK3_EYE_SM_R,
                                               poly(MASK5_INLAY_L, {fill: "#fff"}) + poly(MASK5_INLAY_R, {fill: "#fff"})));

// calling card (02d/02e) with the smaller eyes; 09 plain card, 10 star-printed card
const rnd = new Random(11);
const x0 = 512 - 250, x1 = 512 + 250, y0 = 512 - 300, y1 = 512 + 320;
let card: [number, number][] = [[x0, y0], [x1 - 80, y0], [x1, y0 + 80], [x1, y1]];
for (let i = 1; i < 13; i++) {
  const x = x1 - (x1 - x0) * i / 13;
  card.push([x, y1 + (i % 2 ? rnd.uniform(-22, -4) : rnd.uniform(4, 16))]);
}
card.push([x0, y1 - 10]);
card = rot(card, -12);


function card_icon(name: string, card_fill: string): void {
  const body = `
<rect x="0" y="0" width="1024" height="1024" fill="#0d0d0d"/>
${halftone(900, 900, 15, 700, {step: 30, color: "#3a3a3a"})}
${halftone(110, 120, 11, 420, {step: 30, color: "#3a3a3a"})}
<g transform="translate(500 500) scale(0.84) translate(-512 -512)">
  ${poly(card.map(([x, y]) => [x + 22, y + 22] as [number, number]), {fill: "#fff"})}
  ${poly(card, {fill: RED})}
  <clipPath id="cc">${poly(card, {})}</clipPath><g clip-path="url(#cc)">${card_fill}</g>
</g>
<g transform="translate(556 468) rotate(8) scale(0.8) translate(-548 -524)">
  <path d="${GHOST}" fill="#000" transform="translate(20 20)"/>
  <path d="${GHOST}" fill="#fff"/>
  ${poly(MASK3, {fill: "#000", stroke: "#fff", stroke_width: 22, stroke_linejoin: "miter", stroke_miterlimit: 3, paint_order: "stroke"})}
  ${poly(MASK3_EYE_SM_L, {fill: "#fff"})}${poly(MASK3_EYE_SM_R, {fill: "#fff"})}
</g>`;
  write(name, svg(body), [1024, 64, 32]);
  icon_sizes(name);
}


card_icon("r5-09-card", "");
card_icon("r5-10-card-stars", stars(470, 640, 5, 900, 80, [RED, "#a8000c"], {phase: -Math.PI / 2 - 0.2}));