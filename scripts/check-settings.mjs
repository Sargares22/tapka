// Page check: renders ui/settings.html, the settings window and the welcome window, in a headless
// Chromium browser with no Tauri and no Windows calls, then inspects the resulting DOM.
// Run with: node --test scripts/check-settings.mjs
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
import { test } from 'node:test';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
// Chrome, not Edge: on this machine headless Edge exits with an empty --dump-dom (checked
// 2026-10-04). Both are Chromium, the engine WebView2 uses.
const browser = ['C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
  'C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe'].find(existsSync);

// Returns the page's DOM after its scripts have run for `ms` of virtual time. The page is given a
// stand-in for Tauri whose `get_settings` answers with window.__settings, `running_programs` with
// window.__programs, `pinned_apps` with window.__pinned
// and `bundle_items` with what window.__bundle makes of its arguments, `open_key_set` and
// `key_set_items` with what window.__keySet and window.__keySetItems make, `dock_candidates` with
// window.__candidates, `first_programs` with window.__found, and `save_docked` and `save_meters` fail while window.__saveFails is set, `save_items` while window.__itemsFail is, and waits for window.__itemsHold while it is set; every call is kept in
// window.__calls and the page's event listeners in window.__on, by event name.
// `script` runs after the page's own script and may leave its findings in the DOM; `before` runs
// before it, and `hash` is put after the page's address, as `#welcome` for the welcome window.
function renderedDom(script, ms, settings, { hash = '', before = '' } = {}) {
  assert.ok(browser, 'Google Chrome not found');
  const work = mkdtempSync(join(tmpdir(), 'tapka-check-'));
  try {
    const stub = `<script>window.__calls=[];window.__on={};window.__settings=${JSON.stringify(settings)};window.__programs=[{name:'Paint Studio',exe:'paint.exe'},{name:'Sketch',exe:'sketch.exe'}];window.__TAURI__={core:{invoke:async(c,a)=>{window.__calls.push([c,a]);if((c==='save_docked'||c==='save_meters')&&window.__saveFails)throw 'the file is locked';if(c==='save_items'&&window.__itemsFail)throw 'the file is locked';if(c==='save_items'&&window.__itemsHold)await window.__itemsHold;return c==='get_settings'?JSON.parse(JSON.stringify(window.__settings)):c==='running_programs'?window.__programs:c==='pinned_apps'?window.__pinned:c==='bundle_items'?window.__bundle?.(a):c==='open_key_set'?window.__keySet():c==='key_set_items'?window.__keySetItems(a):c==='save_key_set'?3:c==='dock_candidates'?window.__candidates:c==='first_programs'?window.__found:c==='limit_status'?(window.__limitStatus||null):c==='limit_sign_in'?(window.__signInOpen||null):null}},event:{listen(n,cb){window.__on[n]=cb}}}</script>`;
    const html = readFileSync(join(root, 'ui', 'settings.html'), 'utf8')
      .replace('<head>', '<head>' + stub + `<script>${before}</script>`)
      .replace('</body>', `<script>${script}</script></body>`);
    const file = join(work, 'page.html');
    writeFileSync(file, html);
    return execFileSync(browser, [
      '--headless=new', '--disable-gpu', '--no-first-run', `--user-data-dir=${join(work, 'profile')}`,
      `--virtual-time-budget=${ms}`, '--dump-dom', pathToFileURL(file).href + hash,
    ], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], timeout: 90000 });
  } finally {
    rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
}

const PNG = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';
const found = html => JSON.parse(html.match(/data-check="([^"]*)"/)[1].replaceAll('&quot;', '"').replaceAll('&amp;', '&').replaceAll('&lt;', '<').replaceAll('&gt;', '>'));

// ---------- the settings window
const glyph ='<svg viewBox="0 0 24 24" stroke="currentColor"><path d="M4 4h16"/></svg>';

const settings = {
  items: [
    { raw: { name: 'Снимок', icon: 'snip', hint: 'Выделить область', action: 'hotkey', keys: 'win+shift+s' }, icon: null, glyph, problem: null },
    { raw: { name: 'Диктовка', icon: 'mic', action: 'hotkey', keys: 'ctrl+space', lit: { program: 'recorder.exe', window: 'Recording' } }, icon: null, glyph, problem: null },
    { raw: { name: 'Заметки', action: 'open', target: 'C:\\Tools\\notes.exe' }, icon: PNG, glyph: null, problem: null },
    { raw: { name: 'Потом', action: 'script' }, icon: null, glyph: null, problem: 'unknown action "script"' },
  ],
  // Every kind of item without a hint or a picture, as the list must word it
  kinds: [
    { raw: { name: 'Программа', action: 'open', target: 'C:\\Program Files\\Tool\\tool.exe' } },
    { raw: { name: 'Магазин', action: 'open', target: 'shell:AppsFolder\\Vendor.App_abc!App' } },
    { raw: { name: 'Сайт', action: 'open', target: 'https://www.example.com/feed' } },
    { raw: { name: 'Папка', action: 'open', target: 'C:\\Users\\me\\Pictures' } },
    { raw: { name: 'Файл', action: 'open', target: 'C:\\Users\\me\\plan.txt' } },
    { raw: { name: 'Bluetooth', action: 'open', target: 'ms-settings:bluetooth' } },
    { raw: { name: 'Параметры', action: 'open', target: 'ms-settings:' } },
    { raw: { name: 'Чат', action: 'open', target: 'claude://new' } },
    { raw: { name: 'Вставить', action: 'hotkey', keys: 'ctrl+v' } },
    { raw: { name: 'Голос', action: 'hotkey', keys: 'win+h' } },
    { raw: { name: 'Shift', action: 'hold', keys: 'shift' } },
    { raw: { name: 'Кисть', action: 'hotkey', keys: 'b', only_in: 'paint.exe' }, only: 'Paint Studio' },
  ].map(i => ({ icon: null, glyph: null, problem: null, only: null, ...i })),
  // What a hand may leave in the file: not an object, a name that is not text
  odd: [
    { raw: null, icon: null, glyph: null, problem: 'no name' },
    { raw: 'text', icon: null, glyph: null, problem: 'no name' },
    { raw: { name: 5, action: 'hotkey', keys: 7, hint: { toString: 0 } }, icon: null, glyph: null, problem: 'no name' },
    { raw: { name: 'Крив', action: 'open', target: 'x', hint: { toString: 0 } }, icon: null, glyph: null, problem: null },
    { raw: { name: 'Цел', action: 'open', target: 'x' }, icon: null, glyph: null, problem: null },
  ],
  scale: 1, edge: 'right', theme: 'dark', accent: '#8ab4ff', lang: 'system', russian: true, autostart: false, updates: true, tablet_only: false, click_sound: false,
  version: '1.0.0', error: null,
  presets: [{ id: 'snip', item: { name: 'Снимок', icon: 'snip', hint: 'Выделить область экрана', action: 'hotkey', keys: 'win+shift+s' } },
    { id: 'settings', item: { name: 'Параметры', icon: 'gear', hint: 'Открыть параметры Windows', action: 'open', target: 'ms-settings:' } }],
  pages: ['bluetooth', 'network-wifi', 'sound', 'display', 'nightlight', 'batterysaver', 'notifications', 'printers', 'windowsupdate', 'pen']
    .map(page => ({ item: { name: page === 'bluetooth' ? 'Bluetooth' : page, icon: 'gear', action: 'open', target: 'ms-settings:' + page } })),
  bundles: [{ id: 'tablet', name: 'Планшет', items: [{ name: 'Снимок', icon: 'snip', action: 'hotkey', keys: 'win+shift+s' }] },
    { id: 'text', name: 'Текст', items: [{ name: 'Вставить', icon: 'paste', action: 'hotkey', keys: 'ctrl+v' }, { name: 'Голосовой ввод', icon: 'mic', action: 'hotkey', keys: 'win+h' }] }],
  glyphs: { snip: glyph, mic: glyph, gear: glyph, keyboard: glyph, browser: glyph, folder: glyph },
};
const editing = `(async () => {
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const $ = id => document.getElementById(id);
  const calls = name => window.__calls.filter(c => c[0] === name).map(c => c[1]);
  const last = name => calls(name).pop();
  // The stand-in for Rust keeps the file as it was: each step starts from that list again
  const again = async () => { window.__on.reload(); await sleep(20); };
  const texts = sel => [...document.querySelectorAll(sel)].map(e => e.textContent);
  const kind = n => { $('add').click(); document.querySelectorAll('#body .row')[n].click(); };
  const seg = n => document.querySelectorAll('#body .seg button')[n].click();
  const chip = name => [...document.querySelectorAll('#body .prog')].find(b => b.textContent === name).click();
  // A card saves after reading the settings again
  const save = () => { document.querySelector('#foot .acc').click(); return sleep(20); };
  // Contrast of two colours as CSS computes them, by the WCAG formula
  const lum = c => { const v = c.match(/\\d+/g).slice(0, 3).map(n => n / 255).map(x => x <= .03928 ? x / 12.92 : ((x + .055) / 1.055) ** 2.4); return .2126 * v[0] + .7152 * v[1] + .0722 * v[2]; };
  const contrast = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + .05) / (Math.min(x, y) + .05); };
  const style = (e, p) => getComputedStyle(e)[p];
  await sleep(50);
  const out = {};
  const rows = () => [...document.querySelectorAll('#items .row')];
  out.rows = rows().map(r => r.querySelector('.lbl b').textContent);
  out.lines = rows().map(r => r.querySelector('.lbl small').textContent);
  // No item shows a letter for a picture: each key holds a drawing or an icon
  out.keys = rows().map(r => { const k = r.querySelector('.key'); return [!!k.querySelector('svg, img'), k.textContent.trim()]; });
  out.find = [$('find').textContent, $('find-line').hidden, $('shade').classList.contains('on')];
  out.navRu = texts('.nav span');
  out.theme = document.documentElement.dataset.theme;
  out.accent = document.documentElement.style.getPropertyValue('--accent');
  out.onAccent = document.documentElement.style.getPropertyValue('--on-accent');
  // Cards stand out from the page, and text reads on them, in both themes
  const card = $('items'), page = document.body;
  const measure = () => ({ card: contrast(style(card, 'backgroundColor'), style(page, 'backgroundColor')),
    dim: contrast(style(card.querySelector('.lbl small'), 'color'), style(card, 'backgroundColor')),
    fill: contrast(style($('add'), 'backgroundColor'), style($('add'), 'color')),
    fillOnCard: contrast(style($('add'), 'backgroundColor'), style(card, 'backgroundColor')) });
  out.darkContrast = measure();
  // Look: a change is shown at once and goes to Rust as one setting
  document.querySelector('#theme .th[data-v=light]').click();
  out.themeAfter = document.documentElement.dataset.theme; out.themeCall = last('set_pref');
  out.lightContrast = measure();
  document.querySelectorAll('.swatch')[5].click();
  out.accentCall = last('set_pref'); out.accentLight = measure().fill;
  out.swatches = document.querySelectorAll('.swatch').length; out.firstSwatch = document.querySelector('.swatch').dataset.v;
  $('scale').children[2].click(); out.scaleCall = last('set_pref'); out.capsule = $('capsule').style.transform;
  $('edge').children[0].click(); out.edgeCall = last('set_pref');
  $('autostart').click(); out.autostartCall = last('set_pref');
  $('tablet-only').click(); out.tabletOnlyCall = last('set_pref'); out.tabletOnlyOn = $('tablet-only').classList.contains('on');
  out.soundOff = !$('click-sound').classList.contains('on');
  $('click-sound').click(); out.soundCall = last('set_pref'); out.soundOn = $('click-sound').classList.contains('on');
  out.quit = !!$('quit');
  window.__settings = { ...window.__settings, theme: 'dark' }; await again();
  // The add dialog offers five kinds; a Windows action is added by one tap
  $('add').click();
  out.kinds = texts('#body .row b');
  document.querySelectorAll('#body .row')[1].click();
  out.groups = texts('#body .glabel');
  out.tiles = texts('#body .tile > span:not(.key)');
  document.querySelectorAll('#body .tile')[1].click();
  out.added = last('save_items').items.map(i => i.name); out.addedItem = last('save_items').items[4];
  out.closedAfterAdd = !$('shade').classList.contains('on');
  await again();
  // A page of Windows Settings, from the same tiles
  kind(1); document.querySelectorAll('#body .tile')[4].click();
  out.pageItem = last('save_items').items[4];
  await again();
  // A program pinned to the taskbar: on top of the program list, read anew each time
  window.__pinned = [{ name: 'Paint Studio', target: 'C:\\\\Tools\\\\paint.exe' }, { name: 'Notes', target: 'shell:AppsFolder\\\\Vendor.Notes_abc!App' }];
  kind(0); await sleep(20);
  out.appTitle = $('title').textContent;
  out.pinned = texts('#pinned-list .row b');
  out.appKeys = [...document.querySelectorAll('#body .key')].every(k => k.querySelector('svg, img') && !k.textContent.trim());
  document.querySelectorAll('#pinned-list .row')[1].click();
  out.pinnedItem = last('save_items').items[4];
  await again();
  window.__pinned = [];
  kind(0); await sleep(20);
  out.pinnedNone = document.querySelector('#pinned-list .say').textContent;
  closeDialog();
  // A ready set for one program: one choice for every set; Rust says what it adds, the page puts it at the end
  window.__bundle = a => a.items.some(i => i.keys === 'ctrl+v' && (i.only_in || null) === a.onlyIn) ? []
    : [{ name: 'Вставить', icon: 'paste', action: 'hotkey', keys: 'ctrl+v', ...(a.onlyIn ? { only_in: a.onlyIn } : {}) }];
  kind(4); await sleep(20);
  out.bundleTitle = $('title').textContent;
  out.bundles = texts('#body .bundle b');
  out.bundleKeys = document.querySelectorAll('#body .bundle')[1].querySelectorAll('.key').length;
  out.bundleWhere = document.querySelectorAll('#body .seg').length;
  out.bundleAccent = document.querySelectorAll('#body .bundle .acc').length;
  seg(1); out.bundlePrograms = texts('#body .prog'); chip('Paint Studio');
  // Two quick taps, the second before Rust has answered the first: one set
  const asked = calls('bundle_items').length, saved = calls('save_items').length;
  const go = n => document.querySelectorAll('#body .bundle .btn')[n].click();
  go(1); go(1); go(0); await sleep(20);
  out.bundleTwice = [calls('bundle_items').length - asked, calls('save_items').length - saved];
  out.bundleCall = last('bundle_items');
  out.bundleSaved = last('save_items').items;
  out.bundleToast = $('toast-text').textContent;
  out.bundleClosed = !$('shade').classList.contains('on');
  // Everything of the set already there: nothing is saved and the dialog stays
  window.__settings = { ...window.__settings, items: [...window.__settings.items, { raw: out.bundleSaved[4], icon: null, glyph: null, problem: null, only: 'Paint Studio' }] };
  await again();
  const saves = calls('save_items').length;
  kind(4); await sleep(20); seg(1); chip('Paint Studio');
  go(1); await sleep(20);
  out.bundleAgain = calls('save_items').length - saves;
  out.bundleAgainToast = $('toast-text').textContent;
  closeDialog();
  window.__settings = { ...window.__settings, items: window.__settings.items.slice(0, 4) };
  await again();
  // A set from a file: two buttons under the ready sets. The file shows as one more card; its keys
  // go to the end of the list as the file has them, whatever is chosen above, and one line says
  // what came of it
  const fileSet = [{ name: 'Кисть', icon: 'snip', action: 'hotkey', keys: 'b', only_in: 'absent.exe' },
    { name: 'Нет', action: 'open', target: 'D:/gone.exe' }, { name: 'Снимок', action: 'hotkey', keys: 'win+shift+s' }];
  window.__keySet = () => ({ name: 'От друга', items: fileSet });
  window.__keySetItems = a => ({ added: [a.set[0]], had: 1, missing: 1 });
  const tool = n => document.querySelectorAll('#set-tools .btn')[n].click();
  const cards = () => [...document.querySelectorAll('#body .bundle')];
  kind(4); await sleep(20);
  out.setTools = texts('#set-tools .btn');
  out.setUnder = !!(cards().pop().compareDocumentPosition($('set-tools')) & Node.DOCUMENT_POSITION_FOLLOWING);
  seg(1); chip('Paint Studio');
  tool(0); await sleep(20);
  out.setSave = [last('save_key_set'), $('toast-text').textContent];
  tool(1); await sleep(20);
  const fileCard = cards().pop();
  out.setCard = [cards().length, fileCard.querySelector('b').textContent, fileCard.querySelector('small').textContent, fileCard.querySelectorAll('.key').length, fileCard.querySelector('.btn').textContent];
  const setSaves = calls('save_items').length;
  fileCard.querySelector('.btn').click(); await sleep(20);
  out.setCall = last('key_set_items');
  out.setSaved = last('save_items').items;
  out.setToast = $('toast-text').textContent;
  out.setClosed = !$('shade').classList.contains('on');
  await again();
  // A file that is not a key set: one line, no card, nothing saved
  window.__keySet = () => { throw 'not a key set'; };
  kind(4); await sleep(20); tool(1); await sleep(20);
  out.setBad = [$('toast-text').textContent, cards().length, calls('save_items').length - setSaves];
  closeDialog();
  // A site, file or folder: a bare address is a site
  kind(2);
  const inputs = () => [...document.querySelectorAll('#body input[type=text]')];
  inputs()[0].value = 'example.com'; inputs()[1].value = 'Сайт'; await save();
  out.site = last('save_items').items[4];
  await again();
  // A shortcut: put together with the buttons, or pressed on a keyboard
  kind(3);
  const mods = () => [...document.querySelectorAll('#body .field .btn')];
  mods()[0].click(); mods()[3].click();
  const key = document.querySelector('#body select'); key.value = 'k'; key.onchange();
  out.keysShown = texts('#body .does .kc');
  await save();
  out.keysByButtons = last('save_items').items[4];
  await again();
  kind(3);
  window.dispatchEvent(new KeyboardEvent('keydown', { code: 'F5', ctrlKey: true, shiftKey: true, bubbles: true }));
  await save();
  out.keysPressed = last('save_items').items[4].keys;
  await again();
  // A tap on a row opens its card; the card fits the window without scrolling
  rows()[2].click();
  out.cardTitle = $('title').textContent;
  // Its whole height, scrolled part included, within the 640 of the window less the margins of the shade
  out.cardHeight = Math.round($('dialog').getBoundingClientRect().height - $('body').clientHeight + $('body').scrollHeight);
  out.pathHidden = !document.querySelector('#body details').open && inputs()[2].value === 'C:\\\\Tools\\\\notes.exe';
  // The icon buttons are buttons, folded until asked for
  out.glyphsFolded = document.querySelectorAll('#body .gl').length === 0;
  [...document.querySelectorAll('#body .btn')].find(b => b.textContent === 'Сменить…').click();
  const own = [...document.querySelectorAll('#body .btn')].find(b => b.textContent === 'Свой файл…');
  out.ownButton = [style(own, 'height'), style(own, 'paddingLeft')];
  out.glyphCount = document.querySelectorAll('#body .gl > button').length;
  closeDialog();
  // Editing keeps what the window does not show: the lit rule stays in the item
  rows()[1].click();
  inputs()[0].value = 'Запись'; inputs()[1].value = 'Подсказка';
  await save();
  out.edited = last('save_items').items[1];
  out.editedOthers = last('save_items').items.map(i => i.name);
  await again();
  // A broken item says so in words; the parser's words are under Details
  rows()[3].click();
  out.brokenCard = [document.querySelector('#body .does .problem').textContent, document.querySelector('#body .why').textContent];
  closeDialog();
  // Removing is in the card, takes the item out and offers to put it back
  rows()[0].click(); document.querySelector('#foot .danger').click();
  out.removed = last('save_items').items.map(i => i.name);
  out.toast = $('toast').classList.contains('on');
  $('toast-undo').click(); out.restored = last('save_items').items.map(i => i.name);
  // Order: the first item carried below the second; the dots do not open the card
  const grip = rows()[0].querySelector('.grip'), h = rows()[0].offsetHeight;
  grip.setPointerCapture = () => {};
  const at = (type, y) => grip.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 7, pointerType: 'touch', clientX: 20, clientY: y }));
  at('pointerdown', 100); at('pointermove', 100 + h); at('pointerup', 100 + h);
  out.moved = last('save_items').items.map(i => i.name);
  rows()[0].querySelector('.grip').click();
  out.gripOpens = $('shade').classList.contains('on');
  // An item for one program: its line says which, and the card offers the programs with windows
  window.__settings = { ...window.__settings, items: [...window.__settings.items,
    { raw: { name: 'Кисть', action: 'hotkey', keys: 'b', only_in: 'Paint.exe', own: 1 }, icon: null, glyph: null, problem: null, only: 'Paint Studio' },
    { raw: { name: 'Ластик', action: 'hotkey', keys: 'e', only_in: 'old.exe' }, icon: null, glyph: null, problem: null, only: 'old' }] };
  await again();
  out.tag = rows()[4].querySelector('.lbl small .tag').textContent;
  out.tagLine = rows()[4].querySelector('.lbl small').textContent;
  out.noTag = rows()[0].querySelector('.tag') === null;
  rows()[4].click(); await sleep(20);
  out.whereLabel = [...document.querySelectorAll('#body .field > label')].pop().textContent;
  out.whereSeg = texts('#body .seg button.on');
  out.wherePrograms = texts('#body .prog'); out.whereOn = texts('#body .prog.on');
  // Saved untouched, the field stays as the file has it
  await save();
  out.untouched = last('save_items').items[4];
  await again();
  // A program no longer running is still offered, so it is not lost
  rows()[5].click(); await sleep(20);
  out.keptPrograms = texts('#body .prog'); out.keptOn = texts('#body .prog.on');
  closeDialog();
  // Everywhere: the field goes; one program: the field comes
  rows()[4].click(); await sleep(20);
  seg(0); await save();
  out.everywhere = last('save_items').items[4];
  await again();
  rows()[2].click(); await sleep(20);
  seg(1); const before = calls('save_items').length; await save(); out.needProgram = [calls('save_items').length - before, $('toast-text').textContent];
  chip('Sketch'); await save();
  out.chosen = last('save_items').items[2];
  await again();
  // Every kind of item in words, with no path, address or file name
  window.__settings = { ...window.__settings, items: window.__settings.kinds }; await again();
  out.kindLines = rows().map(r => r.querySelector('.lbl small').textContent);
  out.kindKeys = rows().map(r => { const k = r.querySelector('.key'); return !!k.querySelector('svg') && !k.textContent.trim(); });
  // English: Rust says the language, the page changes every text
  window.__settings = { ...window.__settings, items: window.__settings.kinds.slice(0, 0).concat(window.__first), russian: false, theme: 'light' }; window.__on.reload(); await sleep(50);
  out.navEn = texts('.nav span');
  out.addEn = $('add').textContent; out.linesEn = rows().map(r => r.querySelector('.lbl small').textContent);
  // A file with odd items: the list is still drawn, and an odd item can be opened and removed
  window.__settings = { ...window.__settings, items: window.__settings.odd }; window.__on.reload(); await sleep(50);
  out.oddRows = rows().map(r => r.querySelector('.lbl b').textContent);
  rows()[0].click(); out.oddOpens = $('shade').classList.contains('on');
  document.querySelector('#foot .danger').click(); out.oddRemoved = last('save_items').items.length;
  // Two removals in a hurry, before Rust has answered the first: the second starts from the first
  rows()[0].click(); document.querySelector('#foot .danger').click(); out.oddRemovedTwice = last('save_items').items.length;
  document.documentElement.dataset.check = JSON.stringify(out);
})();`;
const set = found(renderedDom(`window.__first = ${JSON.stringify(settings.items)};` + editing, 5000, settings));

// The card of programs from the quiet line under the items: the programs of this machine, as a dialog
const finding = `(async () => {
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const $ = id => document.getElementById(id);
  const calls = name => window.__calls.filter(c => c[0] === name).map(c => c[1]);
  const chips = () => [...document.querySelectorAll('#body .chip')];
  const buttons = () => [...document.querySelectorAll('#foot button')];
  const press = text => buttons().find(b => b.textContent === text)?.click();
  const open = () => $('shade').classList.contains('on');
  const out = {};
  await sleep(100);
  // Nothing opens by itself, and the machine is not asked for its programs
  out.quiet = [open(), calls('first_programs').length];
  $('find').click(); await sleep(50);
  out.programs = [$('title').textContent, $('body').querySelector('.sub').textContent, chips().map(c => [c.textContent, c.classList.contains('on'), !!c.querySelector('.key img, .key svg')])];
  chips()[1].click(); out.unticked = chips().map(c => c.classList.contains('on'));
  chips()[1].click(); chips()[1].click();
  // The file cannot be written: the card stays as it was, and the window says why
  window.__itemsFail = true; press('Добавить'); await sleep(20);
  out.failed = [open(), $('toast-text').textContent, buttons().find(b => b.textContent === 'Добавить').disabled];
  window.__itemsFail = false;
  // Meanwhile Render was added to the list, written another way: it is not added twice
  window.__settings = { ...window.__settings, items: [...window.__settings.items, { raw: { name: 'Render', action: 'open', target: 'd:/render/RENDER.exe' }, icon: null, glyph: null, problem: null }] };
  window.__on.reload(); await sleep(20);
  press('Добавить'); await sleep(20);
  const saved = calls('save_items').pop();
  out.added = [saved.items.slice(-3), saved.items.length, saved.added, open()];
  // While a save runs, a chip does not let Add go again, and a second press writes nothing
  let release;
  window.__itemsHold = new Promise(r => { release = r; });
  $('find').click(); await sleep(50);
  const before = calls('save_items').length;
  press('Добавить'); await sleep(20);
  chips()[0].click(); chips()[0].click();
  const addButton = buttons().find(b => b.textContent === 'Добавить');
  out.inFlight = [addButton.disabled];
  addButton.disabled = false; addButton.click(); await sleep(20);
  out.inFlight.push(calls('save_items').length - before);
  window.__itemsHold = null; release(); await sleep(20);
  out.inFlight.push(open());
  // Not now adds nothing
  const saves = calls('save_items').length;
  $('find').click(); await sleep(50); press('Не сейчас');
  out.notNow = [open(), calls('save_items').length - saves];
  // Nothing found: a line that says so, and only a way out
  window.__found = []; $('find').click(); await sleep(50);
  out.nothing = [$('body').querySelector('.sub').textContent, chips().length, buttons().map(b => b.textContent)];
  press('Закрыть');
  out.nothingClosed = [open(), calls('close_welcome').length];
  document.documentElement.dataset.check = JSON.stringify(out);
})();`;
const PROGRAMS = [{ name: 'Paint Studio', target: 'C:\\Tools\\paint.exe' }, { name: 'Notes', target: 'shell:AppsFolder\\Vendor.Notes!App' }, { name: 'Render', target: 'D:\\Render\\render.exe' }];
const fp = found(renderedDom(`window.__found = ${JSON.stringify(PROGRAMS)};` + finding, 5000, settings));

test('story 43: the quiet line under the items finds my programs and adds the ticked ones', () => {
  assert.deepEqual(fp.quiet, [false, 0]);
  assert.deepEqual(fp.programs, ['Найти мои программы', 'Отмеченные станут клавишами капсулы. Лишнюю снимите касанием.',
    [['Paint Studio', true, true], ['Notes', true, true], ['Render', true, true]]]);
  assert.deepEqual(fp.unticked, [true, false, true]);
  assert.deepEqual(fp.failed, [true, 'the file is locked', false]);
  // The ticked ones go to the end of the list as programs, the unticked one and the one there does not
  assert.deepEqual(fp.added, [[settings.items[settings.items.length - 1].raw, { name: 'Render', action: 'open', target: 'd:/render/RENDER.exe' }, { name: 'Paint Studio', action: 'open', target: 'C:\\Tools\\paint.exe' }],
    settings.items.length + 2, 1, false]);
  assert.deepEqual(fp.inFlight, [true, 1, false]);
  assert.deepEqual(fp.notNow, [false, 0]);
  assert.deepEqual(fp.nothing, ['Своих программ не нашлось. Добавить их можно в настройках кнопкой «Добавить».', 0, ['Закрыть']]);
  // The settings window never closes the welcome window
  assert.deepEqual(fp.nothingClosed, [false, 0]);
});

// The welcome window of the first run: the same page opened as settings.html#welcome
const welcoming = `(async () => {
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const $ = id => document.getElementById(id);
  const calls = name => window.__calls.filter(c => c[0] === name).map(c => c[1]);
  const press = text => [...$('welcome').querySelectorAll('button')].find(b => b.textContent === text)?.click();
  await sleep(100);
  const out = {};
  // A right click and the reload and print keys do nothing of the browser's
  const menu = () => { const e = new MouseEvent('contextmenu', { bubbles: true, cancelable: true }); $('welcome').dispatchEvent(e); return e.defaultPrevented; };
  const key = (k, ctrlKey) => { const e = new KeyboardEvent('keydown', { key: k, ctrlKey, bubbles: true, cancelable: true }); document.body.dispatchEvent(e); return e.defaultPrevented; };
  out.browser = [menu(), key('F5', false), key('r', true), key('p', true), key('a', true)];
  out.view = [getComputedStyle($('app')).display, $('welcome').hidden, $('welcome').querySelector('h1').textContent, $('welcome').querySelector('.sub').textContent,
    [...$('welcome').querySelectorAll('.chip')].map(c => c.textContent), [...$('welcome').querySelectorAll('.acts button')].map(b => b.textContent)];
  // A grey key's card is no business of this window
  out.card = $('shade').classList.contains('on');
  // Not now, or Close when nothing was found
  for (const text of ['Не сейчас', 'Close']) press(text);
  await sleep(20);
  out.closed = [calls('close_welcome').length, calls('save_items').length];
  press('Добавить'); await sleep(50);
  out.added = [calls('save_items').map(c => [c.items.slice(-2).map(i => i.name), c.added]), calls('close_welcome').length];
  // The window is asked to be as tall as its card, programs whole
  const box = $('welcome');
  // ...once, with the programs found: never while it lists them, which gave a strip of a title
  out.fits = calls('fit_welcome').map(c => c.height);
  out.fit = out.fits[out.fits.length - 1];
  // In a window of that height nothing scrolls, the buttons end with it, and nothing is left between
  document.documentElement.style.height = out.fit + 'px'; await sleep(20);
  const chips = box.querySelector('.chips'), acts = box.querySelector('.acts');
  out.whole = [chips.scrollHeight <= chips.clientHeight, Math.abs(acts.getBoundingClientRect().bottom + 16 - out.fit) < 2,
    Math.abs(acts.getBoundingClientRect().top - 8 - chips.getBoundingClientRect().bottom) < 3];
  // In a shorter one the programs scroll and the buttons still show
  document.documentElement.style.height = '150px'; await sleep(20);
  out.short = [acts.getBoundingClientRect().bottom <= 150, chips.scrollHeight > chips.clientHeight || !chips.children.length];
  document.documentElement.dataset.check = JSON.stringify(out);
})();`;
// The window asks for the programs as soon as the settings come, so they are there before it starts
const wl = found(renderedDom(welcoming, 4000, { ...settings, card: 2 }, { hash: '#welcome', before: `window.__found = ${JSON.stringify([...PROGRAMS, { name: 'Terminal', target: 'C:\Tools\term.exe' }])};` }));
const wlNone = found(renderedDom(welcoming, 4000, { ...settings, russian: false }, { hash: '#welcome', before: 'window.__found = [];' }));

test('story 45: the welcome window is one screen: my programs, Add and Not now', () => {
  assert.deepEqual(wl.view, ['none', false, 'Найти мои программы', 'Отмеченные станут клавишами капсулы. Лишнюю снимите касанием.', ['Paint Studio', 'Notes', 'Render', 'Terminal'], ['Не сейчас', 'Добавить']]);
  assert.equal(wl.card, false);
  // No browser menu on a right click, no reload or print; other keys are left alone
  assert.deepEqual(wl.browser, [true, true, true, true, false]);
  // Not now closes it and adds nothing; Add writes both, says how many were added, and closes it
  assert.deepEqual(wl.closed, [1, 0]);
  assert.deepEqual(wl.added, [[[['Render', 'Terminal'], 4]], 2]);
  // Nothing found: a short line and only a close button, in the language of the settings
  assert.deepEqual(wlNone.view, ['none', false, 'Find my programs', 'No programs of yours were found. Add them in the settings with Add.', [], ['Close']]);
  assert.deepEqual(wlNone.closed, [1, 0]);
  // The window fits its card: as tall as four ticked programs in two rows need, outlines and all,
  // with nothing to scroll; shorter with none; scrolling when cut
  assert.ok(wl.fit > wlNone.fit && wl.fit < 360, `${wl.fit} ${wlNone.fit}`);
  assert.deepEqual([wl.fits.length, wlNone.fits.length], [1, 1]);
  assert.deepEqual(wl.whole, [true, true, true]);
  assert.deepEqual(wlNone.whole, [true, true, true]);
  assert.deepEqual(wl.short, [true, true]);
});

test('the settings window lists the items of the file in words, broken ones included', () => {
  assert.deepEqual(set.rows, ['Снимок', 'Диктовка', 'Заметки', 'Потом']);
  assert.deepEqual(set.lines, ['Выделить область', 'Сочетание Ctrl+Space', 'Программа', 'Клавиша не работает: коснитесь, чтобы исправить']);
  assert.deepEqual(set.keys, [[true, ''], [true, ''], [true, ''], [true, '']]);
  // The card of programs opens only from its quiet line
  assert.deepEqual(set.find, ['Найти мои программы', false, false]);
});

test('an item without a hint is told by its kind, never by its path, address or file', () => {
  assert.deepEqual(set.kindLines, ['Программа', 'Программа', 'Сайт', 'Папка', 'Файл', 'Параметры: Bluetooth', 'Параметры Windows', 'Ссылка',
    'Сочетание Ctrl+V', 'Действие Windows', 'Держит Shift', 'только в Paint StudioСочетание B']);
  for (const line of set.kindLines) assert.doesNotMatch(line, /\\|:\/\/|\.exe|ms-settings:/i);
  // Without a picture of its own an item shows a drawing of its kind, not a letter
  assert.ok(set.kindKeys.every(Boolean));
  assert.deepEqual(set.linesEn, ['Выделить область', 'Shortcut Ctrl+Space', 'Program', 'This key does not work: tap to fix it']);
});

test('theme, accent, size, edge and autostart apply at once and go to Rust one by one', () => {
  assert.deepEqual([set.theme, set.accent, set.onAccent], ['dark', '#8ab4ff', '#fff']);
  assert.equal(set.themeAfter, 'light');
  assert.deepEqual(set.themeCall, { key: 'theme', value: 'light' });
  assert.deepEqual(set.accentCall, { key: 'accent', value: '#ff9a3c' });
  assert.equal(set.swatches, 8);
  assert.equal(set.firstSwatch, '#8ab4ff');
  assert.deepEqual(set.scaleCall, { key: 'scale', value: 1.25 });
  assert.equal(set.capsule, 'scale(1.25)');
  assert.deepEqual(set.edgeCall, { key: 'edge', value: 'left' });
  assert.deepEqual(set.autostartCall, { key: 'autostart', value: true });
  assert.deepEqual(set.tabletOnlyCall, { key: 'tablet_only', value: true });
  assert.equal(set.tabletOnlyOn, true);
  // Story 28: the tap sound is off until switched on
  assert.equal(set.soundOff, true);
  assert.deepEqual(set.soundCall, { key: 'click_sound', value: true });
  assert.equal(set.soundOn, true);
  // Quit lives in the tray
  assert.equal(set.quit, false);
});

test('cards stand out from the page and every text and button reads, in both themes', () => {
  for (const c of [set.darkContrast, set.lightContrast]) {
    assert.ok(c.card >= 1.3, `card ${c.card}`);
    assert.ok(c.dim >= 4.5, `dim text ${c.dim}`);
    assert.ok(c.fill >= 4.5, `button text ${c.fill}`);
    assert.ok(c.fillOnCard >= 3, `button on card ${c.fillOnCard}`);
  }
  // A light orange accent darkens by itself on a button until its white letters read
  assert.ok(set.accentLight >= 4.5, `orange button ${set.accentLight}`);
});

test('an item is added in five ways', () => {
  assert.deepEqual(set.kinds, ['Программа', 'Действие Windows', 'Сайт или файл', 'Сочетание клавиш', 'Готовый набор']);
  assert.deepEqual(set.groups, ['Частые', 'Окна', 'Страницы Параметров']);
  assert.deepEqual(set.tiles.slice(0, 3), ['Снимок', 'Параметры', 'Bluetooth']);
  assert.equal(set.tiles.length, 12);
  assert.deepEqual(set.added, ['Снимок', 'Диктовка', 'Заметки', 'Потом', 'Параметры']);
  assert.deepEqual(set.addedItem, settings.presets[1].item);
  assert.equal(set.closedAfterAdd, true);
  assert.deepEqual(set.pageItem, { name: 'sound', icon: 'gear', action: 'open', target: 'ms-settings:sound' });
  assert.deepEqual(set.site, { name: 'Сайт', action: 'open', target: 'https://example.com' });
  assert.deepEqual(set.keysShown, ['Ctrl', 'Win', 'K']);
  assert.deepEqual(set.keysByButtons, { name: 'Ctrl + Win + K', icon: 'keyboard', action: 'hotkey', keys: 'ctrl+win+k' });
  assert.equal(set.keysPressed, 'ctrl+shift+f5');
});

test('a pinned program is added by one tap from the top of the program list', () => {
  assert.equal(set.appTitle, 'Программа');
  assert.deepEqual(set.pinned, ['Paint Studio', 'Notes']);
  assert.equal(set.appKeys, true);
  assert.deepEqual(set.pinnedItem, { name: 'Notes', action: 'open', target: 'shell:AppsFolder\\Vendor.Notes_abc!App' });
  assert.equal(set.pinnedNone, 'Закреплённых не найдено');
});

test('a ready set goes to the end of the list, for the program chosen, and not twice', () => {
  assert.equal(set.bundleTitle, 'Готовый набор');
  assert.deepEqual(set.bundles, ['Планшет', 'Текст']);
  assert.equal(set.bundleKeys, 2);
  // One "where" for every set, programs by name, and no set button in the accent
  assert.equal(set.bundleWhere, 1);
  assert.equal(set.bundleAccent, 0);
  assert.deepEqual(set.bundlePrograms, ['Paint Studio', 'Sketch']);
  assert.deepEqual(set.bundleTwice, [1, 1]);
  assert.equal(set.bundleCall.id, 'text');
  assert.equal(set.bundleCall.onlyIn, 'paint.exe');
  assert.deepEqual(set.bundleCall.items.map(i => i.name), ['Снимок', 'Диктовка', 'Заметки', 'Потом']);
  assert.deepEqual(set.bundleSaved.map(i => i.name), ['Снимок', 'Диктовка', 'Заметки', 'Потом', 'Вставить']);
  assert.deepEqual(set.bundleSaved[4], { name: 'Вставить', icon: 'paste', action: 'hotkey', keys: 'ctrl+v', only_in: 'paint.exe' });
  assert.equal(set.bundleToast, 'Добавлено клавиш: 1');
  assert.equal(set.bundleClosed, true);
  assert.equal(set.bundleAgain, 0);
  assert.equal(set.bundleAgainToast, 'Все клавиши набора уже есть в списке');
});

test('story 37: keys are saved to a file, and a set from a file is a card that adds its keys with one line of what came of it', () => {
  assert.deepEqual(set.setTools, ['Сохранить мои клавиши…', 'Набор из файла…']);
  assert.equal(set.setUnder, true);
  assert.deepEqual(set.setSave, [{ name: 'Мои клавиши', onlyIn: null }, 'Сохранено клавиш: 3']);
  assert.deepEqual(set.setCard, [3, 'От друга', 'Клавиш: 3', 3, 'Добавить']);
  assert.equal(set.setCall.set.length, 3);
  assert.deepEqual(set.setCall.items.map(i => i.name), ['Снимок', 'Диктовка', 'Заметки', 'Потом']);
  assert.deepEqual(set.setSaved.map(i => i.name), ['Снимок', 'Диктовка', 'Заметки', 'Потом', 'Кисть']);
  assert.equal(set.setSaved[4].only_in, 'absent.exe');
  assert.equal(set.setToast, 'Добавлено 1. Уже были: 1. Нет программы: 1');
  assert.equal(set.setClosed, true);
  assert.deepEqual(set.setBad, ['Это не набор клавиш Tapka', 2, 1]);
});

test('a tap on an item opens its card, which fits the window with its path folded away', () => {
  assert.equal(set.cardTitle, 'Изменить');
  assert.ok(set.cardHeight <= 640 - 36, `card ${set.cardHeight} px`);
  assert.equal(set.pathHidden, true);
  assert.equal(set.glyphsFolded, true);
  assert.deepEqual(set.ownButton, ['34px', '16px']);
  assert.equal(set.glyphCount, 6);
  assert.deepEqual(set.brokenCard, ['Клавиша не работает', 'unknown action "script"']);
});

test('an item is edited, removed, restored and moved; fields the window does not show are kept', () => {
  assert.deepEqual(set.edited, { name: 'Запись', icon: 'mic', action: 'hotkey', keys: 'ctrl+space', lit: { program: 'recorder.exe', window: 'Recording' }, hint: 'Подсказка' });
  assert.deepEqual(set.editedOthers, ['Снимок', 'Запись', 'Заметки', 'Потом']);
  assert.deepEqual(set.removed, ['Диктовка', 'Заметки', 'Потом']);
  assert.equal(set.toast, true);
  assert.deepEqual(set.restored, ['Снимок', 'Диктовка', 'Заметки', 'Потом']);
  assert.deepEqual(set.moved, ['Диктовка', 'Снимок', 'Заметки', 'Потом']);
  assert.equal(set.gripOpens, false);
});

test('odd items in the file do not break the list', () => {
  assert.deepEqual(set.oddRows, ['—', '—', '—', 'Крив', 'Цел']);
  assert.equal(set.oddOpens, true);
  assert.equal(set.oddRemoved, 4);
  assert.equal(set.oddRemovedTwice, 3);
});

test('story 26: the card shows and sets the program an item is for, keeping the rest', () => {
  assert.equal(set.tag, 'только в Paint Studio');
  assert.equal(set.tagLine, 'только в Paint StudioСочетание B');
  assert.equal(set.noTag, true);
  assert.equal(set.whereLabel, 'Где показывать');
  assert.deepEqual(set.whereSeg, ['В одной программе']);
  assert.deepEqual(set.wherePrograms, ['Paint Studio', 'Sketch']);
  assert.deepEqual(set.whereOn, ['Paint Studio']);
  assert.deepEqual(set.untouched, { name: 'Кисть', action: 'hotkey', keys: 'b', only_in: 'Paint.exe', own: 1 });
  assert.deepEqual(set.keptPrograms, ['Paint Studio', 'Sketch', 'old']);
  assert.deepEqual(set.keptOn, ['old']);
  assert.deepEqual(set.everywhere, { name: 'Кисть', action: 'hotkey', keys: 'b', own: 1 });
  assert.deepEqual(set.needProgram, [0, 'Выберите программу']);
  assert.deepEqual(set.chosen, { name: 'Заметки', action: 'open', target: 'C:\\Tools\\notes.exe', only_in: 'sketch.exe' });
});

test('the settings window speaks Russian and English', () => {
  assert.deepEqual(set.navRu, ['Клавиши', 'Индикаторы', 'Соседние панели', 'Вид', 'Общие', 'О программе']);
  assert.deepEqual(set.navEn, ['Keys', 'Indicators', 'Nearby panels', 'Look', 'General', 'About']);
  assert.equal(set.addEn, 'Add');
});

// The indicators in the settings window, a page of their own: rows as the keys' with the dots, the
// arrow and no button; the card renames, changes the source in place, connects and removes; added
// from the program list, an AI service or a file; what the window does not show of a meter stays
const withMeters = { ...settings, meters: [{ raw: { name: 'Render', program: 'C:\\Tools\\render.exe', own: 1 }, icon: PNG, problem: null },
  { raw: { name: 'Backup', file: 'D:\\data\\backup.txt' }, icon: null, problem: null }, { raw: { name: 'Both', program: 'a.exe', file: 'b.txt' }, icon: null, problem: 'more than one of a program, a file and a limit' },
  { raw: { name: 'Claude', limit: 'claude' }, icon: null, problem: null }] };
const meterSettings = `(async () => {
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const $ = id => document.getElementById(id);
  const saved = () => window.__calls.filter(c => c[0] === 'save_meters').map(c => c[1].meters).pop();
  const calls = name => window.__calls.filter(c => c[0] === name).map(c => c[1].service);
  const texts = sel => [...document.querySelectorAll(sel)].map(e => e.textContent);
  const rows = () => [...document.querySelectorAll('#meters .row')];
  const status = s => { window.__limitStatus = { claude: { state: 'sign_in' }, chatgpt: { state: 'ok' }, 'antigravity-gemini': { state: 'missing' }, 'antigravity-claude': { state: 'unknown' }, ...s }; };
  window.__pinned = [{ name: 'Paint Studio', target: 'C:\\\\Apps\\\\paint.exe', app: 'Vendor.Paint' }];
  window.__TAURI__.dialog = { open: async () => 'D:\\\\data\\\\Report.final.txt' };
  // Claude has a meter and was never read: it is being checked
  status({ claude: { state: 'checking' } });
  window.__on.reload(); await sleep(50);
  const out = {};
  // The menu: a page for each list, each showing its own
  const nav = s => document.querySelector('.nav[data-s="' + s + '"]').click();
  const shows = () => [document.querySelector('section.on').id, ...['items', 'meters', 'docked'].map(id => $(id).getClientRects().length > 0)];
  out.navs = texts('.nav span');
  nav('meters'); out.pages = [shows()]; nav('docked'); out.pages.push(shows()); nav('items'); out.pages.push(shows()); nav('meters');
  out.head = $('meters-head').textContent;
  out.primary = document.querySelectorAll('#s-meters .btn.acc').length;
  out.rows = texts('#meters .row .lbl b');
  out.lines = texts('#meters .row .lbl small');
  out.spinner = !!document.querySelector('#meters .state.checking .spin');
  out.inline = [document.querySelectorAll('#meters .row .btn').length, document.querySelectorAll('#meters .row .chev').length];
  // The check ends: Claude is not connected, said in the warning colour, with a dot only when connected
  status({});
  await sleep(2300);
  out.resolved = [texts('#meters .row .lbl small').pop(), !!document.querySelector('#meters .state.sign_in'), !document.querySelector('#meters .state .dot')];
  // Order: the Claude meter carried by its dots to the top goes the capsule's way, by places among
  // the meters the panel uses (the broken one has no dots and is not counted), with its name and
  // no program; the list shows the new order at once
  out.grips = rows().map(r => !!r.querySelector('.grip'));
  const grip = rows()[3].querySelector('.grip'), h = rows()[0].offsetHeight;
  grip.setPointerCapture = () => {};
  const at = (type, y) => grip.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 8, pointerType: 'touch', clientX: 20, clientY: y }));
  at('pointerdown', 400); at('pointermove', 400 - 3 * h); at('pointerup', 400 - 3 * h);
  out.meterMoved = [window.__calls.filter(c => c[0] === 'move_meter').map(c => c[1]), texts('#meters .row .lbl b')];
  window.__on.reload(); await sleep(20);
  out.icon = !!document.querySelector('#meters .row .key img');
  // The card: its name, its source with Change, Remove in red at the bottom; a rename writes the
  // name onto the meter and keeps its other fields
  rows()[0].click(); await sleep(20);
  out.card = [$('title').textContent, document.querySelector('#body .namebox input').value, texts('#body .does .lbl b'), texts('#body .does .lbl small'), texts('#body .does .btn'), texts('#foot .btn'), !!document.querySelector('#foot .btn.danger')];
  document.querySelector('#body .namebox input').value = 'Рендер';
  [...document.querySelectorAll('#foot .btn')].pop().click(); await sleep(50);
  out.renamed = saved();
  window.__on.reload(); await sleep(20);
  // Change: the add choices again; the new source takes the old one's place, with its name
  rows()[1].click(); await sleep(20);
  document.querySelector('#body .does .btn').click(); await sleep(20);
  out.changeTitle = [$('title').textContent, texts('#body .row .lbl b')];
  document.querySelectorAll('#body .row')[1].click(); await sleep(20);
  document.querySelectorAll('#body .row')[1].click(); await sleep(20);
  out.changed = saved();
  window.__on.reload(); await sleep(20);
  const drawn = window.__settings, raws = drawn.meters;
  // The list changed while the choices were open: the source lands on the meter that was changed,
  // wherever it now stands; with that meter gone nothing is written
  rows()[1].click(); await sleep(20);
  document.querySelector('#body .does .btn').click(); await sleep(20);
  window.__settings = { ...drawn, meters: [raws[1], raws[0], raws[2], raws[3]] };
  document.querySelectorAll('#body .row')[1].click(); await sleep(20);
  document.querySelectorAll('#body .row')[1].click(); await sleep(50);
  out.changedMoved = saved();
  window.__settings = drawn; window.__on.reload(); await sleep(20);
  const saves = () => window.__calls.filter(c => c[0] === 'save_meters').length, savesBefore = saves();
  rows()[1].click(); await sleep(20);
  document.querySelector('#body .does .btn').click(); await sleep(20);
  window.__settings = { ...drawn, meters: [raws[0], raws[2], raws[3]] };
  document.querySelectorAll('#body .row')[1].click(); await sleep(20);
  document.querySelectorAll('#body .row')[1].click(); await sleep(50);
  out.changedGone = [saves() - savesBefore, $('toast-text').textContent];
  // Of two meters alike, the one renamed is the one touched
  window.__settings = { ...drawn, meters: [raws[0], raws[0], raws[3]] }; window.__on.reload(); await sleep(20);
  rows()[1].click(); await sleep(20);
  document.querySelector('#body .namebox input').value = 'Второй';
  [...document.querySelectorAll('#foot .btn')].pop().click(); await sleep(50);
  out.renamedSecond = saved().map(m => m.name);
  window.__settings = drawn; window.__on.reload(); await sleep(20);
  // Let go on the broken meter's row: the page shows the order the file gets
  const grip0 = rows()[0].querySelector('.grip'), h0 = rows()[0].offsetHeight;
  grip0.setPointerCapture = () => {};
  const at0 = (type, y) => grip0.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 9, pointerType: 'touch', clientX: 20, clientY: y }));
  at0('pointerdown', 100); at0('pointermove', 100 + 2 * h0); at0('pointerup', 100 + 2 * h0);
  out.ontoBroken = [window.__calls.filter(c => c[0] === 'move_meter').map(c => c[1]).pop(), texts('#meters .row .lbl b')];
  window.__on.reload(); await sleep(20);
  // An AI service in its card: not connected offers Connect, which explains and starts the sign-in;
  // a missing program offers to install it; a failed check offers to check again
  rows()[3].click(); await sleep(20);
  out.notConnected = [$('meter-state').querySelector('.lbl').textContent, texts('#meter-state .btn'), !!$('meter-state').querySelector('.btn.acc')];
  $('meter-state').querySelector('.btn').click(); await sleep(20);
  out.offer = [$('title').textContent, texts('#body .say p'), texts('#foot .btn')];
  [...document.querySelectorAll('#foot .btn')].pop().click(); await sleep(20);
  out.connected = calls('limit_sign_in');
  // A sign-in already open is not opened twice: the page says so
  window.__signInOpen = 'Вход уже открыт';
  rows()[3].click(); await sleep(20);
  $('meter-state').querySelector('.btn').click(); await sleep(20);
  [...document.querySelectorAll('#foot .btn')].pop().click(); await sleep(20);
  out.alreadyOpen = $('toast-text').textContent;
  window.__signInOpen = null;
  status({ claude: { state: 'missing' } }); window.__on.reload(); await sleep(30);
  rows()[3].click(); await sleep(20);
  out.missing = [$('meter-state').querySelector('.lbl').textContent, texts('#meter-state .btn')];
  $('meter-state').querySelector('.btn').click(); await sleep(20);
  out.install = calls('limit_install');
  status({ claude: { state: 'error', reason: 'Не удалось узнать расход' } }); window.__on.reload(); await sleep(30);
  rows()[3].click(); await sleep(20);
  out.failed = [$('meter-state').querySelector('.lbl').textContent, texts('#meter-state .btn')];
  $('meter-state').querySelector('.btn').click(); await sleep(20);
  out.again = calls('limit_check');
  $('close').click();
  status({}); window.__on.reload(); await sleep(30);
  // Added: the kinds with the file last; a program, a file, an AI service
  $('add-meter').click();
  out.kinds = [texts('#body .row .lbl b'), texts('#body .row .lbl small').pop()];
  document.querySelectorAll('#body .row')[0].click(); await sleep(50);
  document.querySelector('#pinned-list .row').click(); await sleep(20);
  out.program = saved();
  window.__on.reload(); await sleep(20);
  $('add-meter').click();
  document.querySelectorAll('#body .row')[2].click(); await sleep(50);
  out.file = saved();
  window.__on.reload(); await sleep(20);
  $('add-meter').click();
  document.querySelectorAll('#body .row')[1].click(); await sleep(20);
  out.services = [$('title').textContent, texts('#body .row .lbl b'), texts('#body .row .lbl small'), !$('back').hidden];
  $('back').click(); await sleep(20);
  out.backTo = texts('#body .row .lbl b');
  // Not connected: added, and Connect offered at once
  document.querySelectorAll('#body .row')[1].click(); await sleep(20);
  document.querySelectorAll('#body .row')[0].click(); await sleep(20);
  out.limit = saved();
  out.limitOffer = [$('shade').classList.contains('on'), $('title').textContent, texts('#body .say p'), texts('#foot .btn')];
  $('close').click();
  window.__on.reload(); await sleep(20);
  // Antigravity, which connects when added: added, nothing offered
  $('add-meter').click();
  document.querySelectorAll('#body .row')[1].click(); await sleep(20);
  document.querySelectorAll('#body .row')[3].click(); await sleep(20);
  out.antigravity = [saved().pop(), $('shade').classList.contains('on')];
  window.__on.reload(); await sleep(20);
  // Removed in its card, and put back
  rows()[0].click(); await sleep(20);
  document.querySelector('#foot .btn.danger').click();
  out.removed = saved();
  out.toast = $('toast').classList.contains('on');
  $('toast-undo').click();
  out.restored = saved();
  // The file cannot be written: the meter comes back, the page says why and reads the file again
  await sleep(20);
  window.__saveFails = true;
  const reads = () => window.__calls.filter(c => c[0] === 'get_settings').length, readsBefore = reads();
  rows()[0].click(); await sleep(20);
  document.querySelector('#foot .btn.danger').click();
  out.failingRows = texts('#meters .row .lbl b');
  await sleep(20);
  out.failedRows = texts('#meters .row .lbl b');
  out.failedToast = $('toast-text').textContent;
  out.readAgain = reads() - readsBefore;
  window.__saveFails = false;
  window.__settings = { ...window.__settings, meters: [] }; window.__on.reload(); await sleep(20);
  out.empty = texts('#meters .say');
  window.__settings = { ...window.__settings, russian: false }; window.__on.reload(); await sleep(20);
  out.en = [$('meters-head').textContent, $('meters-foot').textContent, texts('.nav span')];
  out.privacy = texts('#privacy .lbl b').some(t => t.includes('indicators'));
  out.privacyLimit = texts('#privacy .lbl b').filter(t => t.includes('AI usage')).length;
  document.documentElement.dataset.check = JSON.stringify(out);
})();`;
const ms = found(renderedDom(meterSettings, 9000, withMeters));

test('story 39: indicators have a page, rows like the keys, a card that renames, changes the source, connects and removes', () => {
  assert.deepEqual(ms.navs, ['Клавиши', 'Индикаторы', 'Соседние панели', 'Вид', 'Общие', 'О программе']);
  assert.deepEqual(ms.pages, [['s-meters', false, true, false], ['s-docked', false, false, true], ['s-items', true, false, false]]);
  assert.equal(ms.head, 'ИндикаторыДобавить индикатор');
  assert.equal(ms.primary, 1);
  assert.deepEqual(ms.rows, ['Render', 'Backup', 'Both', 'Claude']);
  assert.deepEqual(ms.lines, ['Программа · render', 'Файл · backup.txt', 'Индикатор не работает: удалите его или исправьте файл настроек', 'Расход ИИ · Claude · Проверяем…']);
  assert.equal(ms.spinner, true);
  assert.deepEqual(ms.inline, [0, 4]);
  assert.deepEqual(ms.resolved, ['Расход ИИ · Claude · Не подключено', true, true]);
  assert.deepEqual(ms.grips, [true, true, false, true]);
  assert.deepEqual(ms.meterMoved, [[{ from: 2, to: 0, name: 'Claude', target: null }], ['Claude', 'Render', 'Backup', 'Both']]);
  assert.equal(ms.icon, true);
  const before = withMeters.meters.map(m => m.raw);
  assert.deepEqual(ms.card, ['Изменить', 'Render', ['Программа'], ['render'], ['Сменить'], ['Удалить', 'Отмена', 'Сохранить'], true]);
  assert.deepEqual(ms.renamed, [{ name: 'Рендер', program: 'C:\\Tools\\render.exe', own: 1 }, ...before.slice(1)]);
  assert.deepEqual(ms.changeTitle, ['Сменить источник', ['Программа', 'Расход ИИ', 'Файл']]);
  assert.deepEqual(ms.changed, [before[0], { name: 'Backup', limit: 'chatgpt' }, ...before.slice(2)]);
  assert.deepEqual(ms.notConnected, ['Не подключено', ['Подключить'], false]);
  assert.deepEqual(ms.offer, ['Claude', ['Откроется официальный вход Claude в браузере. Войдите как обычно, и индикатор оживёт сам.', 'Откроется и служебное окно, оно закроется само после входа.'], ['Не сейчас', 'Подключить']]);
  assert.deepEqual(ms.connected, ['claude']);
  assert.equal(ms.alreadyOpen, 'Вход уже открыт');
  assert.deepEqual(ms.changedMoved, [{ name: 'Backup', limit: 'chatgpt' }, before[0], before[2], before[3]]);
  assert.deepEqual(ms.changedGone, [0, 'Индикатор изменился, пока карточка была открыта: ничего не сохранено']);
  assert.deepEqual(ms.renamedSecond, ['Render', 'Второй', 'Claude']);
  assert.deepEqual(ms.ontoBroken, [{ from: 0, to: 1, name: 'Render', target: 'C:\\Tools\\render.exe' }, ['Backup', 'Render', 'Both', 'Claude']]);
  assert.deepEqual(ms.missing, ['Программа не найдена', ['Установить Claude Code']]);
  assert.deepEqual(ms.install, ['claude']);
  assert.deepEqual(ms.failed, ['Не удалось проверить', ['Проверить ещё']]);
  assert.deepEqual(ms.again, ['claude']);
  assert.deepEqual(ms.kinds, [['Программа', 'Расход ИИ', 'Файл'], 'Для опытных: текстовый файл с числом от 0 до 100']);
  assert.deepEqual(ms.program, [...before, { name: 'Paint Studio', program: 'C:\\Apps\\paint.exe', app: 'Vendor.Paint' }]);
  assert.deepEqual(ms.file, [...before, { name: 'Report.final', file: 'D:\\data\\Report.final.txt' }]);
  assert.deepEqual(ms.services, ['Расход ИИ', ['Claude', 'ChatGPT', 'Antigravity · Gemini', 'Antigravity · Claude и GPT'],
    ['Аккаунт Claude', 'Не подключено', 'Аккаунт ChatGPT', 'Подключено', 'Antigravity, модели Gemini', 'Программа не найдена', 'Antigravity, модели Claude и GPT', 'Подключится при добавлении'], true]);
  assert.deepEqual(ms.backTo, ['Программа', 'Расход ИИ', 'Файл']);
  assert.deepEqual(ms.limit, [...before, { name: 'Claude', limit: 'claude' }]);
  assert.deepEqual(ms.limitOffer, [true, 'Claude', ['Откроется официальный вход Claude в браузере. Войдите как обычно, и индикатор оживёт сам.', 'Откроется и служебное окно, оно закроется само после входа.'], ['Не сейчас', 'Подключить']]);
  assert.deepEqual(ms.antigravity, [{ name: 'Antigravity · Claude и GPT', limit: 'antigravity-claude' }, false]);
  assert.deepEqual(ms.removed, before.slice(1));
  assert.equal(ms.toast, true);
  assert.deepEqual(ms.restored, before);
  assert.deepEqual(ms.failingRows, ['Backup', 'Both', 'Claude']);
  assert.deepEqual(ms.failedRows, ['Render', 'Backup', 'Both', 'Claude']);
  assert.equal(ms.failedToast, 'the file is locked');
  assert.equal(ms.readAgain, 1);
  assert.deepEqual(ms.empty, ['Индикаторов пока нет. Индикатор показывает прогресс программы или расход ИИ.']);
  assert.deepEqual(ms.en, ['IndicatorsAdd an indicator', 'The order can also be changed on the capsule with a long press. Drag the line between the keys and the indicators with a finger.',
    ['Keys', 'Indicators', 'Nearby panels', 'Look', 'General', 'About']]);
  assert.equal(ms.privacy, true);
  assert.equal(ms.privacyLimit, 2);
});

// Docking in the settings window: the docked panels by program, one that goes back by itself
// and one Windows will not let be moved said so; the panels at the edge offered with a tick, those
// docked already left out, by path and class or, for an old entry, by file name; removed and
// restored; a save that fails puts the list back
const notch = { exe: 'notch.exe', path: 'C:\\Apps\\notch.exe', class: 'NotchWindow' };
const withDocked = { ...settings, docked: [
  { raw: { ...notch, own: 1 }, name: 'Notch', icon: PNG, state: 'placed' },
  { raw: 'side.exe', name: 'Side Bar', icon: null, state: 'returns' },
  { raw: { exe: 'lock.exe', path: 'C:\\Apps\\lock.exe', class: 'L' }, name: 'Lock', icon: null, state: 'refused' },
  { raw: 7, name: '—', icon: null, state: 'broken' },
] };
const dockSettings = `(async () => {
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const $ = id => document.getElementById(id);
  const saved = () => window.__calls.filter(c => c[0] === 'save_docked').map(c => c[1].docked).pop();
  const texts = sel => [...document.querySelectorAll(sel)].map(e => e.textContent);
  window.__candidates = [
    { raw: ${JSON.stringify(notch)}, name: 'Notch', icon: ${JSON.stringify(PNG)}, state: 'placed' },
    { raw: { exe: 'side.exe', path: 'C:\\\\Apps\\\\side.exe', class: 'Bar' }, name: 'Side Bar', icon: null, state: 'placed' },
    { raw: { exe: 'notch.exe', path: 'C:\\\\Apps\\\\notch.exe', class: 'NotchPopup' }, name: 'Notch', icon: null, state: 'placed' },
    { raw: { exe: 'dial.exe', path: 'C:\\\\Apps\\\\dial.exe', class: 'D' }, name: 'Dial', icon: null, state: 'placed', window: '21:5:1' },
    { raw: { exe: 'dial.exe', path: 'C:\\\\Apps\\\\dial.exe', class: 'D' }, name: 'Dial', icon: null, state: 'placed', window: '22:5:1' },
    { raw: { exe: 'clock.exe', path: 'C:\\\\Apps\\\\clock.exe', class: 'C' }, name: 'Clock', icon: ${JSON.stringify(PNG)}, state: 'placed' }];
  await sleep(50);
  const out = {};
  out.head = $('docked-head').textContent;
  out.rows = texts('#docked .row .lbl b');
  out.lines = texts('#docked .row .lbl small');
  out.problem = [...document.querySelectorAll('#docked .row .lbl small')].map(e => e.classList.contains('warn'));
  out.icon = !!document.querySelector('#docked .row .key img');
  out.inline = [document.querySelectorAll('#docked .row .btn').length, document.querySelectorAll('#docked .row .chev').length];
  // A panel's card: its state and why, Remove at the bottom
  document.querySelectorAll('#docked .row')[1].click(); await sleep(20);
  out.sheet = [$('title').textContent, texts('#body .does .lbl b'), texts('#body .does .lbl small'), texts('#foot .btn'), !!document.querySelector('#foot .btn.danger')];
  $('close').click();
  out.foot = $('docked-foot').textContent;
  $('add-docked').click(); await sleep(20);
  out.title = $('title').textContent;
  out.offered = texts('#dock-list .row .lbl b');
  out.offeredSub = texts('#dock-list .row .lbl small');
  // Nothing ticked: nothing docked, and the page says to tick
  $('foot').querySelector('.btn.acc').click();
  out.untickedSaved = saved() === undefined;
  out.untickedToast = $('toast-text').textContent;
  const rows = document.querySelectorAll('#dock-list .row');
  rows[2].click(); rows[1].click(); rows[2].click();
  out.ticks = [...rows].map(r => r.classList.contains('on'));
  $('foot').querySelector('.btn.acc').click();
  out.docked = saved();
  out.chosen = window.__calls.filter(c => c[0] === 'save_docked').map(c => c[1].chosen).pop();
  out.closed = !$('shade').classList.contains('on');
  out.afterDock = texts('#docked .row .lbl b');
  window.__settings = withDockedThen; window.__on.reload(); await sleep(20);
  document.querySelectorAll('#docked .row')[0].click(); await sleep(20);
  document.querySelector('#foot .btn.danger').click();
  out.removed = saved();
  out.removedRows = texts('#docked .row .lbl b');
  out.toast = $('toast-text').textContent;
  $('toast-undo').click();
  out.restored = saved();
  out.restoredRows = texts('#docked .row .lbl b');
  // The file cannot be written: the row comes back and the page says why
  window.__saveFails = true;
  document.querySelectorAll('#docked .row')[1].click(); await sleep(20);
  document.querySelector('#foot .btn.danger').click();
  out.failingRows = texts('#docked .row .lbl b');
  await sleep(20);
  out.failedRows = texts('#docked .row .lbl b');
  out.failedToast = $('toast-text').textContent;
  window.__saveFails = false;
  // No panel at the edge
  window.__candidates = [{ raw: ${JSON.stringify(notch)}, name: 'Notch', icon: null, state: 'placed' }];
  $('add-docked').click(); await sleep(20);
  out.none = texts('#dock-list .say');
  $('close').click();
  window.__settings = { ...window.__settings, docked: [] }; window.__on.reload(); await sleep(20);
  out.empty = texts('#docked .say');
  window.__settings = { ...withDockedThen, russian: false }; window.__on.reload(); await sleep(20);
  out.en = [$('docked-head').textContent, $('docked-foot').textContent, ...texts('#docked .row .lbl small')];
  out.privacy = texts('#privacy .lbl b').some(t => t.includes('nearby panels'));
  // A program with several windows the entry could be: the page asks for it to be picked again
  const several = { ...withDockedThen, docked: [{ raw: ${JSON.stringify(notch)}, name: 'Notch', icon: null, state: 'several' }] };
  window.__settings = several; window.__on.reload(); await sleep(20);
  out.several = [...texts('#docked .row .lbl small'), document.querySelector('#docked .row .lbl small').classList.contains('warn')];
  window.__settings = { ...several, russian: false }; window.__on.reload(); await sleep(20);
  out.severalEn = texts('#docked .row .lbl small');
  document.documentElement.dataset.check = JSON.stringify(out);
})();`;
const dk = found(renderedDom(`const withDockedThen = ${JSON.stringify(withDocked)};` + dockSettings, 4000, withDocked));

test('story 41: a panel at the edge is ticked and added, a nearby panel is removed in its card and restored, in Russian and English', () => {
  const raws = withDocked.docked.map(d => d.raw);
  assert.equal(dk.head, 'Соседние панелиДобавить панель');
  assert.deepEqual(dk.rows, ['Notch', 'Side Bar', 'Lock', '—']);
  assert.deepEqual(dk.lines, ['Стоит под капсулой', 'Держит своё место сама, Tapka не может её сдвинуть', 'Windows не разрешает её сдвинуть', 'Запись не работает']);
  assert.deepEqual(dk.problem, [false, true, true, true]);
  assert.equal(dk.icon, true);
  assert.deepEqual(dk.inline, [0, 4]);
  assert.deepEqual(dk.sheet, ['Side Bar', ['Держит своё место сама, Tapka не может её сдвинуть'], ['Панель сама возвращается на своё место, поэтому Tapka её больше не двигает.'], ['Убрать', 'Закрыть'], true]);
  assert.equal(dk.foot, 'Tapka ставит выбранные панели под капсулой и ведёт их вместе с ней.');
  assert.equal(dk.title, 'Панели у края капсулы');
  // The docked window is not offered again, nor any window of the program an old entry names;
  // another window of a docked program is
  assert.deepEqual(dk.offered, ['Notch', 'Dial', 'Dial', 'Clock']);
  assert.deepEqual(dk.offeredSub, ['notch.exe', 'dial.exe', 'dial.exe', 'clock.exe']);
  assert.equal(dk.untickedSaved, true);
  assert.equal(dk.untickedToast, 'Отметьте панели, которые добавить');
  // Two windows of one program and class are one entry: ticking one unticks the other
  assert.deepEqual(dk.ticks, [false, false, true, false]);
  assert.deepEqual(dk.chosen, ['22:5:1']);
  // The entry Rust made for the window is saved as it is; what the window does not show stays
  assert.deepEqual(dk.docked, [...raws, { exe: 'dial.exe', path: 'C:\\Apps\\dial.exe', class: 'D' }]);
  assert.equal(dk.closed, true);
  assert.deepEqual(dk.afterDock, ['Notch', 'Side Bar', 'Lock', '—', 'Dial']);
  assert.deepEqual(dk.removed, raws.slice(1));
  assert.deepEqual(dk.removedRows, ['Side Bar', 'Lock', '—']);
  assert.equal(dk.toast, 'Панель убрана: Notch');
  assert.deepEqual(dk.restored, raws);
  assert.deepEqual(dk.restoredRows, ['Notch', 'Side Bar', 'Lock', '—']);
  assert.deepEqual(dk.failingRows, ['Notch', 'Lock', '—']);
  assert.deepEqual(dk.failedRows, ['Notch', 'Side Bar', 'Lock', '—']);
  assert.equal(dk.failedToast, 'the file is locked');
  assert.deepEqual(dk.none, ['У края капсулы сейчас нет панелей других программ поверх окон']);
  assert.deepEqual(dk.empty, ['Соседних панелей пока нет. Панель другой программы у того же края можно поставить под капсулу.']);
  assert.deepEqual(dk.en, ['Nearby panelsAdd a panel', 'Tapka puts the chosen panels under the capsule and carries them along.',
    'Stands under the capsule', 'Keeps its own place, Tapka cannot move it', 'Windows does not allow moving it', 'This entry does not work']);
  assert.equal(dk.privacy, true);
  assert.deepEqual(dk.several, ['Несколько окон — выберите заново', true]);
  assert.deepEqual(dk.severalEn, ['Several windows — pick again']);
});

const lostSettings = {
  ...settings,
  items: [
    settings.items[0],
    { raw: { name: 'Потом', action: 'script' }, icon: null, glyph: null, problem: 'unknown action "script"' },
    { raw: { name: 'Paint', action: 'open', target: 'C:\\Apps\\app-1.2.3\\Paint.exe', mine: 1 }, icon: null, glyph: null, problem: null, lost: true, found: 'D:\\Other\\Paint.exe' },
  ],
  docked: [{ raw: { exe: 'dial.exe', path: 'C:\\Apps\\dial.exe', class: 'D' }, name: 'Dial', icon: null, state: 'missing' }],
  repaired: [{ name: 'Sketch', path: 'C:\\Apps\\Sketch\\1.3.0\\sketch.exe' }],
  card: 2,
};
const lostSettingsScript = `(async () => {
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const $ = id => document.getElementById(id);
  const texts = sel => [...document.querySelectorAll(sel)].map(e => e.textContent);
  await sleep(50);
  const out = {};
  // Opened from a grey key: the window shows that item's card, with its path open to choose
  out.card = [$('shade').classList.contains('on'), $('title').textContent, document.querySelector('#body .namebox input').value,
    document.querySelector('#body .does small').textContent, document.querySelector('#body details').open];
  $('close').click();
  out.rowLine = [texts('#items .row .lbl small')[2], document.querySelectorAll('#items .row .lbl small')[2].classList.contains('problem')];
  out.repaired = [$('repaired').hidden, texts('#repaired .lbl b'), texts('#repaired .lbl small')];
  out.dock = [texts('#docked .row .lbl small'), document.querySelector('#docked .row .lbl small').classList.contains('warn')];
  // Read again, Rust no longer asks for the card nor has the line: neither comes back
  window.__settings = { ...window.__settings, card: null, repaired: [] }; window.__on.reload(); await sleep(20);
  out.again = [$('shade').classList.contains('on'), $('repaired').hidden];
  window.__settings = { ...window.__settings, russian: false, repaired: [{ name: 'Sketch', path: 'D:\\\\sketch.exe' }] }; window.__on.reload(); await sleep(20);
  out.en = [texts('#repaired .lbl b')[0], texts('#items .row .lbl small')[2], texts('#docked .row .lbl small')[0]];
  const rows = () => document.querySelectorAll('#items .row');
  const name = () => document.querySelector('#body .namebox input');
  const last = c => window.__calls.filter(x => x[0] === c).map(x => x[1]).pop();
  // Found in another folder: offered on the card, written only by a tap on Use it
  rows()[2].click(); await sleep(20);
  const offer = document.querySelector('#body .inline .sub');
  out.offer = [offer && offer.textContent, !!last('use_path')];
  offer.parentElement.querySelector('.btn.acc').click(); await sleep(20);
  out.used = [last('use_path'), $('shade').classList.contains('on')];
  // A card with an edit not saved yet stays when a grey key asks for another card
  rows()[2].click(); await sleep(20);
  name().value = 'Paint 2';
  window.__settings = { ...window.__settings, card: 0 }; window.__on.reload(); await sleep(20);
  out.busy = [$('shade').classList.contains('on'), name().value, $('toast-text').textContent];
  // Meanwhile the panel put the path right: the save changes the name on the item as it is now
  window.__settings = { ...window.__settings, card: null, items: window.__settings.items.map((it, n) => n === 2 ? { ...it, raw: { ...it.raw, target: 'C:\\\\Apps\\\\app-1.3\\\\Paint.exe' }, lost: false, found: null } : it) };
  window.__on.reload(); await sleep(20);
  document.querySelector('#foot .acc').click(); await sleep(30);
  out.saved = last('save_items').items[2];
  // Without an edit, the card asked for opens in place of the one on screen
  rows()[2].click(); await sleep(20);
  window.__settings = { ...window.__settings, card: 0 }; window.__on.reload(); await sleep(20);
  out.replaced = name().value;
  document.documentElement.dataset.check = JSON.stringify(out);
})();`;
const ls = found(renderedDom(lostSettingsScript, 4000, lostSettings));

test('story 42: a tap on a grey key opens its card; the window says which paths were updated and which programs are gone', () => {
  assert.deepEqual(ls.card, [true, 'Изменить', 'Paint', 'Программа не найдена', true]);
  assert.deepEqual(ls.rowLine, ['Программа не найдена', true]);
  assert.deepEqual(ls.repaired, [false, ['Путь обновлён: Sketch'], ['C:\\Apps\\Sketch\\1.3.0\\sketch.exe']]);
  assert.deepEqual(ls.dock, [['Программа не найдена'], true]);
  assert.deepEqual(ls.again, [false, true]);
  assert.deepEqual(ls.en, ['Path updated: Sketch', 'Program not found', 'Program not found']);
});

test('story 42: a program found in another folder is offered on its card; an open card keeps its edits and saves onto the fresh item', () => {
  assert.deepEqual(ls.offer, ['Found in D:\\Other\\Paint.exe', false]);
  assert.deepEqual(ls.used, [{ target: 'C:\\Apps\\app-1.2.3\\Paint.exe' }, false]);
  assert.deepEqual(ls.busy, [true, 'Paint 2', 'Save or close the open card first']);
  assert.deepEqual(ls.saved, { name: 'Paint 2', action: 'open', target: 'C:\\Apps\\app-1.3\\Paint.exe', mine: 1 });
  assert.equal(ls.replaced, 'Снимок');
});
