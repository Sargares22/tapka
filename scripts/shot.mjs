// Pictures of the settings window and the welcome window in both themes, into target/shots. The page
// is rendered in headless Chrome with sample data and a stand-in for Tauri, so this shows
// layout, texts, icons and themes, and nothing about real windows. The capsule is no page: its
// pictures come from `cargo run --example stand -- --shots <folder>`. Run: node scripts/shot.mjs
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(root, 'target', 'shots');
const chrome = ['C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe'].find(existsSync);
if (!chrome) throw new Error('Google Chrome not found');
mkdirSync(out, { recursive: true });

const glyphs = Object.fromEntries(readdirSync(join(root, 'glyphs')).filter(f => f.endsWith('.svg'))
  .map(f => [f.slice(0, -4), readFileSync(join(root, 'glyphs', f), 'utf8')]));
const sample = [
  { name: 'Snip', icon: 'snip', hint: 'Select a screen area', action: 'hotkey', keys: 'win+shift+s' },
  { name: 'Paste', icon: 'paste', hint: 'Paste the clipboard', action: 'hotkey', keys: 'ctrl+v' },
  { name: 'Voice typing', icon: 'mic', action: 'hotkey', keys: 'win+h' },
  { name: 'Notes', action: 'open', target: 'C:\\Tools\\notes.exe' },
  { name: 'File Explorer', icon: 'folder', action: 'hotkey', keys: 'win+e' },
  // Every built-in icon, so a new one can be looked at next to the others
  ...Object.keys(glyphs).map(icon => ({ name: icon, icon, action: 'hotkey', keys: 'f1' })),
];

function shoot(name, size, data, after = '', hash = '') {
  const work = mkdtempSync(join(tmpdir(), 'tapka-shot-'));
  const stub = `<script>window.__on={};window.__TAURI__={core:{invoke:async c=>(${JSON.stringify(data)})[c]??null},event:{listen(n,cb){window.__on[n]=cb}}}</script>`;
  const html = readFileSync(join(root, 'ui', 'settings.html'), 'utf8').replace('<head>', '<head>' + stub).replace('</body>', after + '</body>');
  writeFileSync(join(work, 'page.html'), html);
  execFileSync(chrome, ['--headless=new', '--disable-gpu', '--hide-scrollbars', '--force-device-scale-factor=2', `--window-size=${size}`,
    '--default-background-color=00000000', `--user-data-dir=${join(work, 'profile')}`, '--virtual-time-budget=1500',
    `--screenshot=${join(out, name + '.png')}`, pathToFileURL(join(work, 'page.html')).href + hash], { stdio: 'ignore' });
  rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  console.log(join('target', 'shots', name + '.png'));
}

for (const [theme, accent] of [['dark', '#8ab4ff'], ['light', '#ff8a3d']]) {
  const settings = {
    meters: [{ raw: { name: 'Notes', program: 'C:\\Tools\\notes.exe' }, icon: null, problem: null }, { raw: { name: 'backup', file: 'D:\\backup.txt' }, icon: null, problem: null },
      { raw: { name: 'Claude', limit: 'claude' }, icon: null, problem: null }, { raw: { name: 'ChatGPT', limit: 'chatgpt' }, icon: null, problem: null }],
    docked: [{ raw: 'sidebar.exe', name: 'Sidebar', icon: null, state: 'placed' }, { raw: 'dials.exe', name: 'Dials', icon: null, state: 'returns' },
      { raw: 'guard.exe', name: 'Guard', icon: null, state: 'refused' }],
    items: sample.map(raw => ({ raw, icon: null, glyph: glyphs[raw.icon] || null, problem: null })),
    scale: 1, edge: 'right', theme, accent, lang: 'en', russian: false, autostart: false, updates: true, tablet_only: false, version: '0.0.0', error: null,
    presets: sample.slice(0, 3).map(item => ({ id: item.icon, item })), pages: [], bundles: [], glyphs, update: { state: 'none' },
  };
  shoot('settings-' + theme, '880,1100', { get_settings: settings });
  // The welcome window of the first run, in English and in Russian, and with nothing found; the card
  // of programs from the line under the items
  const first = [{ name: 'Paint Studio', target: 'C:\Tools\paint.exe' }, { name: 'Notes', target: 'C:\Tools\notes.exe' }, { name: 'Browser', target: 'C:\Tools\browser.exe' },
    { name: 'Mail', target: 'C:\Tools\mail.exe' }, { name: 'Sketchbook with a long name', target: 'C:\Tools\sketch.exe' }, { name: 'Terminal', target: 'C:\Tools\term.exe' },
    { name: 'Music', target: 'C:\Tools\music.exe' }, { name: 'Calendar', target: 'C:\Tools\calendar.exe' }];
  // Headless Chrome keeps a window wider than this one: the page is held to its size
  const small = '<style>html,body{width:420px!important;height:360px!important}</style>';
  shoot('welcome-' + theme, '420,360', { get_settings: settings, first_programs: first }, small + "<script>setTimeout(()=>document.querySelectorAll('#welcome .chip')[2].click(),300)</script>", '#welcome');
  shoot('welcome-ru-' + theme, '420,360', { get_settings: { ...settings, russian: true }, first_programs: first.slice(0, 3) }, small, '#welcome');
  // Four programs: the window as tall as its card says (fit_welcome), the rest of the picture empty
  const fitted = "<script>{const ask=window.__TAURI__.core.invoke;window.__TAURI__.core.invoke=(c,a)=>{if(c==='fit_welcome'){document.documentElement.style.setProperty('height',a.height+'px','important');document.body.style.setProperty('height',a.height+'px','important')}return ask(c,a)}}</script>";
  shoot('welcome-four-' + theme, '420,360', { get_settings: settings, first_programs: first.slice(0, 4) }, small.replace('height:360px!important', 'height:auto') + fitted, '#welcome');
  shoot('welcome-none-' + theme, '420,360', { get_settings: settings, first_programs: [] }, small, '#welcome');
  shoot('find-line-' + theme, '880,640', { get_settings: { ...settings, russian: true } }, "<script>setTimeout(()=>document.getElementById('find-line').scrollIntoView({block:'center'}),100)</script>");
  shoot('find-' + theme, '880,640', { get_settings: { ...settings, russian: true }, first_programs: first.slice(0, 5) }, "<script>setTimeout(()=>document.getElementById('find').click(),200)</script>");
  // A path put right, and a key and a docked panel whose program is gone
  const lostSettings = { ...settings, items: settings.items.map(i => ({ ...i, lost: i.raw.name === 'Notes' })), repaired: [{ name: 'Sketch', path: 'C:\\Apps\\Sketch\\app-1.3.0\\sketch.exe' }],
    docked: [...settings.docked, { raw: { exe: 'clock.exe', path: 'C:\\Apps\\clock.exe' }, name: 'Clock', icon: null, state: 'missing' }] };
  shoot('lost-settings-' + theme, '880,640', { get_settings: lostSettings });
  shoot('lost-docked-' + theme, '880,640', { get_settings: lostSettings }, "<script>setTimeout(()=>show('docked'),100)</script>");
  // The card of a grey key whose program was found in another folder: it offers that place
  const offered = { ...lostSettings, items: lostSettings.items.map(i => i.lost ? { ...i, found: 'D:\\Portable\\notes.exe' } : i), card: 3 };
  shoot('lost-card-' + theme, '880,640', { get_settings: offered });
  // The three list pages in Russian. Claude is not connected, ChatGPT is; Antigravity's program is
  // missing for one group, and the other connects when added
  const ru = { ...settings, russian: true };
  const limitStatus = { claude: { state: 'sign_in' }, chatgpt: { state: 'ok' }, 'antigravity-gemini': { state: 'missing' }, 'antigravity-claude': { state: 'unknown' } };
  const page = s => `<script>setTimeout(()=>show('${s}'),300)</script>`;
  shoot('page-keys-' + theme, '880,640', { get_settings: ru, limit_status: limitStatus }, page('items'));
  shoot('page-meters-' + theme, '880,640', { get_settings: ru, limit_status: limitStatus }, page('meters'));
  shoot('page-docked-' + theme, '880,640', { get_settings: ru, limit_status: limitStatus }, page('docked'));
  // An indicator's card: Claude, not connected, with Connect; a nearby panel's card that keeps its place
  shoot('meter-card-' + theme, '880,640', { get_settings: ru, limit_status: limitStatus }, "<script>setTimeout(()=>{show('meters');document.querySelectorAll('#meters .row')[2].click()},300)</script>");
  shoot('docked-card-' + theme, '880,640', { get_settings: ru, limit_status: limitStatus }, "<script>setTimeout(()=>{show('docked');document.querySelectorAll('#docked .row')[1].click()},300)</script>");
  // Adding an indicator: the kinds, the AI services with where each stands, and Connect explained
  const kinds = "document.getElementById('add-meter').click()", services = kinds + ";document.querySelectorAll('#body .row')[1].click()";
  shoot('meter-kinds-' + theme, '880,640', { get_settings: ru, limit_status: limitStatus }, `<script>setTimeout(()=>{show('meters');${kinds}},300)</script>`);
  shoot('meter-limit-' + theme, '880,640', { get_settings: ru, limit_status: limitStatus }, `<script>setTimeout(()=>{show('meters');${services}},300)</script>`);
  shoot('meter-limit-offer-' + theme, '880,640', { get_settings: ru, limit_status: limitStatus },
    `<script>setTimeout(()=>{show('meters');${services};setTimeout(()=>document.querySelectorAll('#body .row')[0].click(),100)},300)</script>`);
  // The panels at the edge offered, with one ticked
  shoot('dock-pick-' + theme, '880,640', { get_settings: settings, dock_candidates: [{ raw: { exe: 'clock.exe' }, name: 'Clock', icon: null }, { raw: { exe: 'notes.exe' }, name: 'Notes', icon: null }] },
    "<script>setTimeout(()=>{show('docked');document.getElementById('add-docked').click();setTimeout(()=>document.querySelector('#dock-list .row').click(),100)},100)</script>");
  // The Look section, in Russian and with its switch on
  shoot('look-' + theme, '880,640', { get_settings: { ...settings, russian: true, tablet_only: true } }, "<script>setTimeout(()=>show('look'),100)</script>");
}
