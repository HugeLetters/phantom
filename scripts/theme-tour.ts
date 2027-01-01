// Shows a whole theme, for a look over its design: sheets of every control and surface in every state, their motion at real
// speed and 4x slower, and a person's ways through the app as videos of the whole window. The app runs headless, on scenes of
// its own and its in-memory service, and gets what a person gives it: a pointer, presses, keys. Nothing opens on screen.
//
//   bun scripts/theme-tour.ts THEME OUT [sheets] [videos] [flows] [--only=TEXT] [--app=PATH] [--lock=PATH] [--keep]
//
// THEME        phantom-thieves, joses-shop, full-moon or dark-hour, as `gui.json` names it
// OUT          the folder for sheets/*.png, components.mp4, components-4x-slower.mp4, flows/*.mp4, flows.mp4,
//              flows-reduce-motion.mp4 and frame-times.txt
// --only       only the sheets, components and flows whose name has TEXT, or one of several with commas between
// --app        the app to run (target/debug/phantom-gui): any build with the feature `headless`, its crates optimized for speed
// --keep       keeps what it made on the way, and says where
// --lock       a program each batch of renders is run through, so they take turns with others'
// Needs ffmpeg, and Google Chrome for the sheets' layout.
import { mkdirSync, readFileSync, rmSync, writeFileSync, existsSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { $ } from 'bun';
import { FLOWS, SHEETS, type Ev, type Flow, type Row, type Take } from './theme-tour-scenes';

const words = process.argv.slice(2).filter(a => !a.startsWith('--')), [theme, where, ...what] = words;
const opt = (name: string) => process.argv.find(a => a.startsWith(`--${name}=`))?.slice(name.length + 3);
if (!theme || !where) { console.error(readFileSync(import.meta.path, 'utf8').split('\n').filter(l => l.startsWith('//')).join('\n')); process.exit(2); }
const out = resolve(where), work = join(tmpdir(), `theme-tour-${theme}-${process.pid}`), app = resolve(opt('app') ?? 'target/debug/phantom-gui');
const lock = opt('lock'), only = opt('only') ?? '', does = (w: string) => !what.length || what.includes(w);
const CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
// The app reads its theme from the data folder, which also keeps the run off the person's own.
const data = join(work, 'data');
mkdirSync(data, { recursive: true }); mkdirSync(join(out, 'sheets'), { recursive: true }); mkdirSync(join(out, 'flows'), { recursive: true });
const half = { theme, settings: {} };
writeFileSync(join(data, 'gui.json'), JSON.stringify({ look_preset: { light: half, dark: half } }));
const env = { ...process.env, PHANTOM_DATA_DIR: data, PHANTOM_DOWNLOAD_DIR: join(work, 'downloads') };

// The app's video goes through the `ffmpeg` it finds first: this one cuts it to `CROP`, where that's set, and has the
// graphics chip encode it, as it's encoded again. (Rune cuts a video only to an element, with no room round it.)
const bin = join(work, 'bin'), real = Bun.which('ffmpeg')!; mkdirSync(bin, { recursive: true });
writeFileSync(join(bin, 'ffmpeg'), `#!/bin/sh
cut=; for a; do shift; case "$cut$a" in
  -preset|-crf) cut=x; continue ;; x*) cut=; continue ;; libx264) a=h264_videotoolbox ;; pad=*|scale=*) a="\${CROP:+crop=$CROP,}$a" ;;
esac; set -- "$@" "$a"; done
exec ${real} "$@"
`, { mode: 0o755 });
env.PATH = `${bin}:${env.PATH}`;

const quote = (s: string) => `'${s.replaceAll("'", `'\\''`)}'`;
/** Runs the app once for each of `jobs`, in batches that start nothing new after 90 s, and gives what each printed. */
async function run(jobs: string[][]): Promise<string[]> {
  const said: string[] = [], name = (k: number) => join(work, `said-${k}`);
  while (said.length < jobs.length) {
    if (said.length) await Bun.sleep(8000);
    const file = join(work, 'batch.sh'), from = said.length;
    for (let k = from; k < jobs.length; k++) rmSync(name(k), { force: true });
    writeFileSync(file, 'began=$(date +%s)\n' + jobs.slice(from).map((job, k) => {
      const set = job.filter(a => a.startsWith('CROP=')), rest = job.filter(a => !a.startsWith('CROP='));
      return `[ $(($(date +%s) - began)) -lt 90 ] || exit 0\nenv ${[...set, app, ...rest].map(quote).join(' ')} > ${quote(name(from + k))} 2>&1`;
    }).join('\n'));
    await $`${lock ? [resolve(lock)] : []} sh ${file}`.env(env).nothrow().quiet();
    if (!existsSync(name(from))) throw new Error(`${lock ?? 'sh'} ran nothing`);
    for (let k = from; k < jobs.length && existsSync(name(k)); k++) {
      const text = readFileSync(name(k), 'utf8');
      if (!/frame cpu/.test(text)) console.error(`${jobs[k].join(' ')}\n${text.slice(-600)}`);
      said.push(text);
    }
  }
  return said;
}
const ffmpeg = (...args: (string | number)[]) => $`${real} -v error -y ${args.map(String)}`;
const H264 = ['-c:v', 'libx264', '-crf', '17', '-preset', 'medium', '-pix_fmt', 'yuv420p', '-movflags', '+faststart'];

// What the app says is where, from `--tree`.
type Rect = [number, number, number, number];
type Tree = { elements: { path: string; rect: Rect }[]; tooltip?: { text: string; rect: Rect }; pointer?: { at: [number, number] }; viewport: [number, number] };
const trees = (base: string, n: number): (Tree | undefined)[] =>
  Array.from({ length: n }, (_, i) => `${base}.${i}.json`).map(f => (existsSync(f) ? JSON.parse(readFileSync(f, 'utf8')) : undefined));
const rectOf = (tree: Tree | undefined, key: string) => tree?.elements.find(e => e.rect?.[2] > 0 && (`/${e.path}`).endsWith(`/${key}`))?.rect;
const union = (rects: Rect[]): Rect => {
  const [x, y] = [0, 1].map(k => Math.min(...rects.map(r => r[k]))), [a, b] = [0, 1].map(k => Math.max(...rects.map(r => r[k] + r[k + 2])));
  return [x, y, a - x, b - y];
};
/** The tooltips that were open in `seen`, `every` seconds apart, as marks: a headless run draws a look's own only from them (`scenes::scripted_tip`). */
function tips(seen: (Tree | undefined)[], every: number): Ev[] {
  let last = ''; const marks: Ev[] = [];
  seen.forEach((tree, i) => {
    const t = tree?.tooltip, now = t ? `tip ${t.rect.join(' ')} ${t.text}` : 'tip';
    if (tree && now !== last && (last || t)) { marks.push({ t: i * every, type: 'mark', name: now }); last = now; }
  });
  return marks;
}
const args = (t: Take | Flow, events: Ev[], name: string) => {
  const script = join(work, `${name}.json`), [w, h] = t.size ?? [960, 540];
  writeFileSync(script, JSON.stringify(events.toSorted((a, b) => a.t! - b.t!)));
  return ['--script', script, ...(t.scene ? ['--scene', t.scene] : []), ...(t.window ? ['--window', t.window] : []), '--size', `${w}x${h}`, '--theme', 'dark'];
};
const EVERY = 0.1;
/** Plays `events` without pictures, and says what's where at each moment. */
async function probe(list: { take: Take | Flow; events: Ev[]; name: string; secs: number }[]) {
  await run(list.map(({ take, events, name, secs }) => {
    const times = Array.from({ length: Math.floor(secs / EVERY) }, (_, i) => (i * EVERY).toFixed(3));
    return [...args(take, events, name), '--scale', '1', '--tree', join(work, `${name}.tree`), '--tree-at', times.join(','), '--at', secs.toFixed(3)];
  }));
  return list.map(({ name, secs }) => trees(join(work, `${name}.tree`), Math.floor(secs / EVERY)));
}

// A take: the scene, set up, then each row's control in one state after another.
const STEP = 1.1, AFTER = 0.2, SEEN = STEP - 0.05;
const STATES: Record<string, (key: string) => Ev[]> = {
  'at rest': () => [], 'pointed at': key => [{ type: 'move', key }], pressed: key => [{ type: 'down', key }], // Tab and back, so the focus is one that came by keys.
  keyboard: key => [{ focus_key: key }, { t: 0.05, type: 'key', name: 'Tab' }, { t: 0.1, type: 'key', name: 'Tab', shift: true }],
};
const isOnly = (...names: string[]) => names.some(n => only.split(',').some(o => n.toLowerCase().includes(o.toLowerCase())));
function play(take: Take) {
  const [w] = take.size ?? [960, 540], setup = take.setup ?? [], from = Math.max(0.6, ...setup.map(e => e.t! + 0.8)), off = take.off ?? [w - 3, 3];
  const events = [...setup], steps: { row: Row; say: string; at: number }[] = []; let t = from, held = false;
  for (const row of take.rows) for (const state of row.states ?? Object.keys(STATES)) {
    const [say, does] = typeof state === 'string' ? [state, STATES[state](row.key)] : state;
    // The pointer leaves what it was on, and a held press ends where nothing takes it.
    events.push({ t, type: 'move', x: off[0], y: off[1] }); if (held) events.push({ t: t + 0.02, type: 'up', x: off[0], y: off[1] });
    for (const e of does) events.push({ ...e, t: t + AFTER + (e.t ?? 0) });
    held = does.some(e => e.type === 'down') && !does.some(e => e.type === 'up'); steps.push({ row, say, at: t }); t += STEP;
  }
  return { take, events, steps, from, secs: t + 0.2 };
}
const takes = SHEETS.flatMap(s => s.takes.map((take, i) => ({ sheet: s.name, name: `${s.name}-${i}`, ...play(take) }))).filter(t => isOnly(t.sheet, ...t.take.rows.map(r => r.name)));
type Shown = (typeof takes)[number] & { view: Map<Row, Rect> };
let shown: Shown[] = [];
if (takes.length && (does('sheets') || does('videos'))) {
  const seen = await probe(takes);
  shown = takes.map((t, i) => {
    t.events.push(...tips(seen[i], EVERY));
    const view = new Map<Row, Rect>(), [w, h] = t.take.size ?? [960, 540];
    for (const row of t.take.rows) {
      const at = t.steps.filter(s => s.row === row).map(s => seen[i][Math.floor((s.at + SEEN) / EVERY)]), keys = row.crop ?? [row.key];
      const rects = keys.flatMap(k => at.map(tree => rectOf(tree, k)).filter(r => !!r)) as Rect[];
      if (!rects.length) { console.error(`${t.name}: nothing called ${keys}`); continue; }
      const [x, y, a, b] = union(row.crop ? rects : rects.slice(0, 1)), pad = row.pad ?? 12, l = Math.max(0, x - pad), u = Math.max(0, y - pad);
      view.set(row, [l, u, Math.min(w, x + a + pad) - l, Math.min(h, y + b + pad) - u]);
    }
    return { ...t, view };
  });
}
const px = ([x, y, w, h]: Rect, s: number) => `crop=${[w, h, x, y].map(v => 2 * Math.round((v * s) / 2)).join(':')}`;
const page = async (html: string, file: string, w: number, h: number, scale = 2) => {
  const at = join(work, 'page.html'); writeFileSync(at, html);
  await $`${CHROME} --headless=new --disable-gpu --hide-scrollbars --allow-file-access-from-files --default-background-color=00000000 --force-device-scale-factor=${scale} --window-size=${w},${h} --screenshot=${file} file://${at}`.quiet();
};
const FONT = `*{margin:0;box-sizing:border-box}body{font:500 13px/18px -apple-system,sans-serif;color:#eee}`;

if (does('sheets')) {
  const S = 4;
  await run(shown.map(t => {
    const dir = join(work, `stills-${t.name}`); rmSync(dir, { recursive: true, force: true });
    return [...args(t.take, t.events, t.name), '--scale', String(S), '--fps', '60', '--every', String(Math.round(STEP * 60)), '--start', (t.from + SEEN).toFixed(4),
      '--frames', String(Math.round(STEP * 60) * (t.steps.length - 1) + 1), '--out', dir];
  }));
  for (const sheet of SHEETS) {
    let html = '', height = 60, width = 600;
    for (const t of shown.filter(t => t.sheet === sheet.name)) {
      const dir = join(work, `stills-${t.name}`), frames = existsSync(dir) ? readdirSync(dir).filter(f => f.endsWith('.png')).sort() : [];
      for (const [row, r] of t.view) {
        // A control is shown twice as large and under it as large as it is; a whole surface only as it is.
        const big = row.whole ? 0 : 2, cells: string[] = [], one = r[2] * (big || 1) + 18, across = Math.max(1, Math.floor(1560 / one));
        for (const [i, step] of t.steps.entries()) {
          if (step.row !== row || !frames[i]) continue;
          const name = `${t.name}-${i}.png`;
          await ffmpeg('-i', join(dir, frames[i]), '-vf', px(r, S), join(work, name));
          const img = (k: number) => (k ? `<img src="${name}" style="width:${r[2] * k}px;height:${r[3] * k}px;display:block;margin-top:8px">` : '');
          cells.push(`<div><p>${step.say}</p>${img(big)}${img(1)}</div>`);
        }
        html += `<section><h2>${row.name}</h2><div style="display:flex;flex-wrap:wrap;gap:14px 18px;width:${one * Math.min(across, cells.length)}px">${cells.join('')}</div></section>`;
        height += Math.ceil(cells.length / across) * (r[3] * (big + 1) + (big ? 48 : 40)) + 15; width = Math.max(width, 210 + one * Math.min(across, cells.length));
      }
    }
    if (html) await page(`<style>${FONT}body{background:#5b5f66;padding:20px}h1{font-size:20px;margin-bottom:8px}section{display:flex;gap:18px;padding:14px 0;border-top:1px solid #fff3}h2{width:150px;font-size:14px;flex:none}p{color:#ddd}</style><h1>${sheet.title}</h1>${html}`,
      join(out, 'sheets', `${sheet.name}.png`), Math.ceil(width), Math.ceil(height));
  }
  console.log(`sheets: ${join(out, 'sheets')}`);
}

const list = (files: string[]) => { const f = join(work, 'list.txt'); writeFileSync(f, files.map(f => `file '${f}'`).join('\n')); return f; };
const join_ = (files: string[], to: string) => ffmpeg('-f', 'concat', '-safe', 0, '-i', list(files), '-c', 'copy', '-movflags', '+faststart', to);
if (does('videos')) {
  // Recorded at 240 pictures a second, so that the slow ones show what's between two frames of 60; each control by itself.
  const S = 3, normal: string[] = [], slow: string[] = [];
  const rows = shown.flatMap(t => [...t.view].map(([row, [x, y, w, h]], i) => ({ t, row, r: [Math.floor(x), Math.floor(y), 2 * Math.ceil(w / 2), 2 * Math.ceil(h / 2)], name: `${t.name}-${i}`, steps: t.steps.filter(s => s.row === row) })))
    // A surface that only stands there has its motion in the flows.
    .filter(({ steps }) => steps.length > 1 || steps[0].say !== 'at rest');
  await run(rows.map(({ t, r, name, steps }) => [...args(t.take, t.events, t.name), '--scale', String(S), `CROP=${[r[2], r[3], r[0], r[1]].map(v => v * S).join(':')}`, '--fps', '240', '--bitrate', '60M', '--start', steps[0].at.toFixed(4),
    '--duration', (steps.length * STEP).toFixed(3), '--video', join(work, `${name}.mp4`)]));
  for (const { row, r, name, steps } of rows) {
    const label = join(work, `${name}-label.png`), k = Math.min(1240 / r[2], 620 / r[3], 5);
    await page(`<style>${FONT}body{font-size:26px;line-height:32px;padding:16px 24px}</style>${row.name}<span style="color:#aaa"> · ${steps.map(s => s.say).join(' · ')}</span>`, label, 1280, 64, 1);
    for (const [speed, files] of [[1, normal], [4, slow]] as const) {
      const file = join(work, `${name}-at-${speed}.mp4`);
      await ffmpeg('-i', join(work, `${name}.mp4`), '-i', label, '-filter_complex',
        `[0]setpts=${speed}*PTS,fps=60,scale=${2 * Math.round((r[2] * k) / 2)}:${2 * Math.round((r[3] * k) / 2)}:flags=lanczos,pad=1280:720:(ow-iw)/2:64+(oh-84-ih)/2:color=0x26282c[v];[v][1]overlay=0:0`, ...H264, file);
      files.push(file);
    }
  }
  if (normal.length) { await join_(normal, join(out, 'components.mp4')); await join_(slow, join(out, 'components-4x-slower.mp4')); }
  console.log(`videos: ${normal.length} components`);
}

/** A flow's events with the pointer travelling to each place, `GLIDE` seconds a way, and its way as points in time. */
const GLIDE = 0.45, ease = (f: number) => f * f * (3 - 2 * f);
function travel(events: Ev[], seen: (Tree | undefined)[], start: [number, number]) {
  const path: [number, number, number][] = [[0, ...start]], all: Ev[] = []; let [x, y] = start;
  const go = (from: number, to: number, nx: number, ny: number) => {
    const n = Math.max(1, Math.round((to - from) * 60)); path.push([from, x, y]);
    for (let i = 1; i <= n; i++) all.push({ t: from + ((to - from) * i) / n, type: 'move', x: x + (nx - x) * ease(i / n), y: y + (ny - y) * ease(i / n) });
    path.push([to, nx, ny]); [x, y] = [nx, ny];
  };
  for (const e of events.toSorted((a, b) => a.t! - b.t!)) {
    if (!['move', 'tap', 'secondary-click', 'down', 'drag', 'scroll'].includes(e.type as string)) { all.push(e); continue; }
    const at = seen[Math.ceil((e.t! + 0.03) / EVERY)]?.pointer?.at ?? [x, y], { key: _, ...rest } = e, last = path.at(-1)![0];
    go(Math.max(last, e.t! - GLIDE), e.t!, at[0], at[1]);
    if (e.type === 'drag') { all.push({ t: e.t!, type: 'down', x, y }); go(e.t!, e.t! + (e.dur as number), x + ((e.dx as number) ?? 0), y + ((e.dy as number) ?? 0)); all.push({ t: e.t! + (e.dur as number) + 0.02, type: 'up', x, y }); }
    else if (e.type !== 'move') all.push({ ...rest, x, y });
  }
  return { all, path };
}
if (does('flows')) {
  const flows = FLOWS.filter(f => isOnly(f.name)), S = 2, W = 1920, H = 1280;
  const plain = flows.map(f => ({ take: f, events: f.events.map(e => (e.type === 'drag' ? { ...e, type: 'move' } : e)), name: f.name, secs: f.secs }));
  const first = await probe(plain), went = flows.map((f, i) => travel(f.events, first[i], f.start ?? [700, 440]));
  // Played again with the pointer travelling: what it rests on then may open a tooltip.
  const second = await probe(flows.map((f, i) => ({ take: f, events: went[i].all, name: `${f.name}-went`, secs: f.secs })));
  const cursor = join(work, 'cursor.png');
  await page(`<style>*{margin:0}</style><svg width="26" height="36" viewBox="-2 -2 22 31"><path d="M0 0V23L5.4 17.8 9 26.2 12.9 24.5 9.3 16.3H16.8Z" fill="#000" stroke="#fff" stroke-width="1.7"/></svg>`, cursor, 26, 36, 1);
  const times: string[] = [];
  for (const [kind, more] of [['', []], ['-reduced', ['--prefer', 'reduce-motion']]] as const) {
    const job = (f: Flow, i: number, from: number, to: number) => [...args(f, [...went[i].all, ...tips(second[i], EVERY)], `${f.name}-all`), '--scale', String(S), '--fps', '60',
      '--start', String(from), '--duration', String(to - from), ...more], files: string[] = [];
    // In pieces, so that a batch is short; the app plays its way to where each starts.
    const pieces = flows.flatMap((f, i) => (f.skip ? [[0, f.skip[0]], [f.skip[1], f.secs]] : [[0, f.secs]]).flatMap(([a, b]) =>
      Array.from({ length: Math.ceil((b - a) / 12) }, (_, k) => ({ f, i, from: a + k * 12, to: Math.min(b, a + k * 12 + 12), file: join(work, `${f.name}${kind}-${a}-${k}`) }))));
    await run(pieces.map(p => [...job(p.f, p.i, p.from, p.to), '--bitrate', '60M', '--keys', 'bottom-right', '--video', `${p.file}.mp4`]));
    for (const p of pieces) {
      const way = (k: 1 | 2) => went[p.i].path.reduceRight((rest, [t, ...at], n, all) => {
        const [u, ...to] = all[n + 1] ?? [t, ...at], here = (at[k - 1] * S).toFixed(1), f = `((t-${t.toFixed(3)})/${(u - t).toFixed(3)})`;
        return rest ? `if(lt(t,${u.toFixed(3)}),${u > t && to[k - 1] !== at[k - 1] ? `${here}+${((to[k - 1] - at[k - 1]) * S).toFixed(1)}*${f}^2*(3-2*${f})` : here},${rest})` : here;
      }, '');
      await ffmpeg('-i', `${p.file}.mp4`, '-loop', 1, '-i', cursor, '-filter_complex', `[0]setpts=PTS-STARTPTS+${p.from}/TB[v];[v][1]overlay=x='${way(1)}':y='${way(2)}':eval=frame:shortest=1,setpts=PTS-STARTPTS,`
        + `scale='min(iw,${W})':'min(ih,${H})':force_original_aspect_ratio=decrease,pad=${W}:${H}:(ow-iw)/2:(oh-ih)/2:color=0x26282c,fps=60`, ...H264, `${p.file}-done.mp4`);
    }
    for (const f of flows) { const file = join(kind ? work : join(out, 'flows'), `${f.name}.mp4`); await join_(pieces.filter(p => p.f === f).map(p => `${p.file}-done.mp4`), file); files.push(file); }
    // Drawn once more and kept nowhere, for the times: making a video slows the frames down.
    const said = await run(flows.map((f, i) => job(f, i, 0, Math.min(f.secs, 16))));
    flows.forEach((f, i) => times.push(`${f.name}${kind}: ${said[i].split('\n').filter(l => /frame cpu|wall/.test(l)).map(l => l.replace('rune: ', '')).join('; ')}`));
    if (files.length === FLOWS.length) await join_(files, join(out, kind ? 'flows-reduce-motion.mp4' : 'flows.mp4'));
  }
  if (flows.length === FLOWS.length) writeFileSync(join(out, 'frame-times.txt'), `${theme}, a frame's time on the processor, headless at 2x, low priority\n${times.join('\n')}\n`);
  console.log(times.join('\n'));
}
if (process.argv.includes('--keep')) console.log(`kept: ${work}`); else rmSync(work, { recursive: true, force: true });
