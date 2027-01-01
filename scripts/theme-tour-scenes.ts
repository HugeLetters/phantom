// What `theme-tour.ts` shows: the app's scenes (`gui/src/scenes.rs`), and what's done in each. A control is named by its key in
// `--tree`. It's the same for every theme.

/** A script's event, as Rune reads it (`--script`); in a state, `t` counts from the state's start. */
export type Ev = { t?: number; type?: string; key?: string; [more: string]: unknown };
/** A state: one that every control has, by its name, or one of its own with what brings it. */
type State = string | [string, Ev[]];
/** A control in each of its states. `crop`: what's shown, in place of the control; `whole`: a surface, shown only at real size. */
export type Row = { name: string; key: string; states?: State[]; crop?: string[]; pad?: number; whole?: boolean };
export type Take = { scene: string; window?: 'settings'; size?: [number, number]; setup?: Ev[]; off?: [number, number]; rows: Row[] };
export type Flow = { name: string; scene: string; window?: 'settings'; size?: [number, number]; secs: number; skip?: [number, number]; start?: [number, number]; events: Ev[] };

const LINK = 'magnet:?xt=urn:btih:5e1f0a7c93d24b68e0c51b7a2f9d8346b0ce71da&dn=Cosmos%20Laundromat%20(2015)';
const NOBODY = 'magnet:?xt=urn:btih:00000000000000000000000000000000000000ff&dn=Nobody';
// Jose's shop draws its tabs without their own keys.
const settingsTab = (n: number) => process.argv[2] === 'joses-shop' ? `settings-tabs/#0/segment${n}` : `settings-tabs-${n}`;
const settings = 'settings' as const, tap = (key: string, t = 0): Ev => ({ t, type: 'tap', key }), key = (name: string, t = 0, more = {}): Ev => ({ t, type: 'key', name, ...more });
const still: State[] = ['at rest'], open = (what: string, more: Ev[] = []): State => ['open', [tap(what), ...more]];
const surface = (name: string, scene: string, what: string, more: Partial<Take & Row> = {}): Take => {
  const { window, size, setup, off, ...row } = more;
  return { scene, window, size, setup, off, rows: [{ name, key: what, states: still, whole: true, pad: 24, ...row }] };
};

export const SHEETS: { name: string; title: string; takes: Take[] }[] = [
  { name: '1-buttons', title: 'Buttons', takes: [
    { scene: 'tour', setup: [tap('magnet-field', 0.1), { t: 0.3, paste: LINK }], rows: [{ name: 'Main', key: 'add' }, { name: 'Ordinary, on the window', key: 'add-file' }] },
    { scene: 'tour', rows: [{ name: 'Main, off', key: 'add', states: ['at rest', 'pointed at', 'pressed'] }, { name: 'Icon, in a row', key: 'toggle-button-2', states: ['at rest', 'pointed at', 'pressed'] }] },
    { scene: 'clash-many', rows: [{ name: 'Destructive, in a dialog', key: 'clash-replace' }, { name: 'Ordinary, in a dialog', key: 'clash-use-existing' },
      { name: 'Main, in a dialog', key: 'clash-rename' }, { name: 'Text only', key: 'clash-show-all' }, { name: 'Icon', key: 'clash-reveal-0' }, { name: "The dialog's ×", key: 'close' }] },
    { scene: 'settings', window: settings, rows: [{ name: 'In Settings', key: 'choose-folder' }] },
    { scene: 'settings-presets', window: settings, rows: [{ name: 'A saved theme, in use', key: 'preset-0-edit' }, { name: 'Delete, which asks', key: 'preset-0-delete', states: ['at rest', 'pointed at', ['asks', [tap('preset-0-delete')]]] }] },
  ] },
  { name: '2-fields', title: 'Fields', takes: [
    { scene: 'tour', rows: [{ name: 'The link', key: 'magnet-field', states: ['at rest', 'pointed at', ['typing', [tap('magnet-field')]], ['a link in it', [{ t: 0, paste: LINK }]]] }] },
    { scene: 'tour', setup: [tap('magnet-field', 0.1), { t: 0.2, paste: NOBODY }, tap('add', 0.4)], rows: [{ name: 'Refused', key: 'magnet-field', states: still, crop: ['magnet-field', 'add-file'], pad: 40 }] },
    { scene: 'lost', rows: [{ name: 'Off', key: 'magnet-field', states: still }] },
    { scene: 'settings-network', window: settings, rows: [{ name: 'In Settings', key: 'port-field', states: ['at rest', 'pointed at', ['typing', [tap('port-field')]]] }] },
    { scene: 'settings-taken', window: settings, rows: [{ name: 'In Settings, refused', key: 'listen_port', states: still, pad: 4 }] },
    { scene: 'rename', rows: [{ name: 'A name typed over', key: 'details-header', states: still, pad: 8 }] },
    { scene: 'rename-refused', rows: [{ name: 'A name refused', key: 'details-header', states: still, pad: 30 }] },
  ] },
  { name: '3-switches', title: 'Switch, checkbox, choices', takes: [
    { scene: 'settings', window: settings, rows: [{ name: 'Switch', key: 'keep-awake-switch', states: ['at rest', 'pointed at', 'pressed', 'keyboard', ['turned on', [tap('keep-awake-switch')]], ['turned off', [tap('keep-awake-switch')]]] }] },
    { scene: 'clash-many', rows: [{ name: 'Checkbox', key: 'clash-apply-to-rest', states: ['at rest', 'pointed at', 'pressed', 'keyboard', ['ticked', [tap('clash-apply-to-rest')]]] }] },
    { scene: 'settings-colors', window: settings, size: [600, 560], rows: [{ name: 'Dropdown', key: 'edit-theme-both-trigger' },
      { name: 'Its list', key: 'edit-theme-both-trigger', states: [open('edit-theme-both-trigger'), ['by keys', [key('ArrowDown'), key('ArrowDown', 0.2)]]], crop: ['edit-sheet'], pad: 0, whole: true }] },
    { scene: 'settings-presets', window: settings, rows: [{ name: 'Chips ☀ ☾', key: 'preset-0-light' }, { name: 'Chip ◐', key: 'preset-1-both' }] },
  ] },
  { name: '4-tabs', title: 'Tabs', takes: [
    { scene: 'settings', window: settings, rows: [{ name: "Settings' tabs", key: settingsTab(1), states: ['at rest', 'pointed at', 'pressed', 'keyboard', ['picked', [tap(settingsTab(1))]]], crop: ['settings-tabs'] }] },
    { scene: 'details', rows: [{ name: "The pane's tabs", key: 'tab-info', states: ['at rest', 'pointed at', 'pressed', 'keyboard', ['picked', [tap('tab-info')]]], crop: ['tab-files', 'tab-info'] }] },
  ] },
  { name: '5-colors-icons', title: 'Swatches, color picker, App icon pictures', takes: [
    { scene: 'settings-customize', window: settings, rows: [{ name: 'Swatch', key: 'customize-primary-light-swatch' }, { name: 'Color picker', key: 'customize-primary-light-swatch', states: [open('customize-primary-light-swatch')], crop: ['customize-sheet', 'customize-primary-light-popup'], whole: true }] },
    { scene: 'settings-icons', window: settings, rows: [{ name: 'App icon', key: 'icon-pair-0' }] },
    surface("The App icon's sheet", 'settings-icons', 'icons-sheet', { window: settings }),
    surface('Edit App icon', 'settings-customize', 'customize-sheet', { window: settings }),
  ] },
  { name: '6-list', title: "The torrent list: rows, titles, a torrent's status", takes: [
    { scene: 'tour', size: [960, 620], rows: [
      { name: 'Row', key: '5', states: ['at rest', 'pointed at', 'pressed', ['selected', [tap('5')]], ['selected, pointed at', [{ type: 'move', key: '5' }]], ['two selected', [{ type: 'key', name: 'ArrowDown', shift: true }]]], crop: ['5', '6'], pad: 8, whole: true },
      { name: 'Title', key: 'size', states: ['at rest', 'pointed at', ['sorted by', [tap('size')]], ['the other way', [tap('size')]], 'pressed'], crop: ['size', 'down'], pad: 6 }] },
    surface('Every status', 'tour', 'table', { size: [960, 620], pad: 10 }),
    surface('More of them', 'halted', 'table', { pad: 10 }),
    surface('Short of space', 'free-space', 'table', { pad: 10 }),
  ] },
  { name: '7-details', title: 'The details pane: files and info', takes: [
    { scene: 'files-priorities', size: [960, 620], rows: [{ name: 'Files', key: 'files/viewport/rows/2', states: ['at rest', 'pointed at', ['chosen', [tap('files/viewport/rows/2')]], ['with the one off', [key('ArrowUp', 0, { shift: true })]]], crop: ['details'], whole: true, pad: 8 }] },
    surface('Info', 'info-tab', 'details', { pad: 8 }),
    surface("Files that don't match", 'dont-match', 'details', { pad: 8 }), surface('An error', 'pane-error', 'details', { pad: 8 }),
  ] },
  { name: '8-floats', title: 'What floats: menus, ⌘P, notices, tooltips', takes: [
    surface("A torrent's menu", 'row-menu-move-to', 'row-menu-menu', { crop: ['row-menu-menu', 'row-menu-item5-sub-menu'], setup: [{ t: 0.1, type: 'move', key: 'row-menu-item5' }] }),
    surface('The main menu, greyed items', 'main-menu-torrent-away', 'app', { pad: 0 }),
    surface('⌘P', 'palette-empty', 'palette-panel', { pad: 30 }), surface('⌘P, a word typed', 'palette-q-mov', 'palette-panel', { pad: 30 }),
    { scene: 'mixed', rows: [{ name: 'Notices', key: 'notices-trigger', states: [open('notices-trigger')], crop: ['app'], whole: true }] },
    { scene: 'tour', rows: [{ name: 'Tooltip with keys', key: 'add-file', states: ['pointed at'], crop: ['add-file'], pad: 60 }, { name: 'Tooltip', key: 'toggle-button-4', states: ['pointed at'], pad: 50 }] },
  ] },
  { name: '9-dialogs', title: 'Dialogs and sheets', takes: [
    surface('A clash', 'clash', 'app'), surface('Many', 'clashes', 'app'), surface('A question', 'resume-asks', 'app'), surface('The folder browser', 'place-folders', 'app'), surface('A new folder', 'place-new-folder', 'app'),
    surface('The theme, one for both', 'settings-colors', 'settings-sheet', { window: settings }), surface('The theme, split', 'settings-sheet-themes', 'settings-sheet', { window: settings }),
    surface('Save as…', 'settings-save-as', 'settings-sheet', { window: settings }), surface('Replace?', 'settings-replace', 'settings-sheet', { window: settings }),
  ] },
  { name: 'a-windows', title: 'Whole windows: empty, trouble, Settings', takes: [
    ...[['Empty', ''], ['Connecting', 'connecting'], ['Lost', 'lost'], ['Out of date', 'outdated'], ['Hard to reach', 'reach']].map(([name, scene]) => surface(name, scene, 'app')),
    surface('General', 'settings', 'settings-sheet', { window: settings }), surface('Network', 'settings-network', 'settings-sheet', { window: settings }), surface('A folder gone', 'settings-folder-gone', 'settings-sheet', { window: settings }),
    surface('Appearance', 'settings-presets', 'settings-sheet', { window: settings }),
    surface('Smallest window', 'details', 'app', { size: [640, 320] }), surface('Large window', 'details', 'app', { size: [1600, 1000] }),
  ] },
];

const size: [number, number] = [960, 640];
export const FLOWS: Flow[] = [
  { name: '1-paste-a-link', scene: 'tour', size, secs: 46, skip: [13, 35], events: [tap('magnet-field', 1.2), { t: 1.9, paste: LINK }, tap('add', 3), { t: 5.5, type: 'move', x: 300, y: 560 }] },
  { name: '2-around-the-list', scene: 'tour', size, secs: 16, events: [
    { t: 1.2, type: 'move', key: '3' }, { t: 1.8, type: 'move', key: '7' }, { t: 2.3, type: 'move', key: '5' }, tap('5', 2.8), { t: 4, type: 'move', key: '8' }, tap('8', 4.5), tap('tab-info', 5.6), tap('tab-files', 6.6), tap('3', 7.4),
    ...[8.4, 8.8, 9.2, 9.4, 9.6, 9.8].map(t => key('ArrowDown', t)), ...[10.2, 10.6].map(t => key('ArrowUp', t, { shift: true })), key(' ', 11.6), key('Tab', 12.6), key('Tab', 13.1), key('Tab', 13.6), key('Escape', 14.6)] },
  { name: '3-move-with-a-clash', scene: 'tour', size, secs: 15, events: [{ t: 1.2, type: 'secondary-click', key: '6' }, { t: 2.4, type: 'move', key: 'row-menu-item5' }, { t: 3.2, type: 'move', key: 'row-menu-item5-sub-item1' }, tap('row-menu-item5-sub-item3', 4),
    { t: 5.8, type: 'move', key: 'clash-replace' }, { t: 6.6, type: 'move', key: 'clash-cancel' }, tap('clash-rename', 7.6), { t: 9, type: 'type', text: 'fedora (copy)', every: 0.05 }, tap('clash-move', 11)] },
  { name: '4-delete-and-undo', scene: 'tour', size, secs: 11, events: [tap('5', 1.2), key('Backspace', 2.6, { cmd: true }), tap('notices-trigger', 4.6), { t: 6, type: 'move', x: 300, y: 300 }, key('Escape', 6.6), key('z', 7.6, { cmd: true })] },
  { name: '5-command-palette', scene: 'tour', size, secs: 13, events: [tap('5', 1), key('p', 2.2, { cmd: true }), { t: 3.2, type: 'type', text: 'mov', every: 0.14 }, key('Enter', 4.6), key('ArrowDown', 5.4), key('ArrowDown', 5.8), key('Enter', 6.6),
    key('p', 8.2, { cmd: true }), { t: 8.9, type: 'type', text: 'pau', every: 0.14 }, key('Enter', 10.2)] },
  { name: '6-settings', scene: 'settings', window: settings, size: [640, 560], secs: 24, start: [320, 420], events: [
    { t: 1, type: 'double-click', key: 'seed-ratio-field' }, { t: 1.8, type: 'type', text: '1.5', every: 0.12 }, key('Enter', 2.6), tap('keep-awake-switch', 3.6), tap(settingsTab(1), 5), tap(settingsTab(2), 6.2), tap('active-edit', 7.6),
    tap('edit-names-both-trigger', 9.2), key('ArrowDown', 10.2), key('ArrowDown', 10.5), key('Enter', 11), tap('edit-primary-both-swatch', 12.4), { t: 14, type: 'drag', key: 'edit-primary-both-square', dx: 50, dy: 30, dur: 1.2 }, { t: 16, type: 'drag', key: 'edit-primary-both-bar', dx: 0, dy: 60, dur: 1.4 },
    key('Escape', 18.4), tap('edit-cancel', 20), { t: 21.6, type: 'move', x: 320, y: 500 }] },
  { name: '7-errors', scene: 'tour-drive', size, secs: 14, events: [tap('magnet-field', 1), { t: 1.5, paste: NOBODY }, tap('add', 2.4), tap('5', 4.2), { t: 6.6, type: 'move', key: 'details-location' }, { t: 9, type: 'move', key: 'notices-trigger' }] },
  // From the largest: a video is as large as the window it starts with.
  { name: '8-resize', scene: 'details', size: [1600, 1000], secs: 9, start: [1300, 900], events: [{ t: 1, type: 'resize', dw: -960, dh: -680, dur: 3.5 }, { t: 5.2, type: 'resize', dw: 960, dh: 680, dur: 2.6 }] },
];
