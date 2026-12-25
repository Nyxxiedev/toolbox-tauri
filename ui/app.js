// Application shell: sidebar, routing, toasts, job panel, file pickers and the
// Ctrl+K command palette. Tool pages live in ./pages/*.js and receive `ctx`.

import { ICON, GROUPS, TOOLS, toolById } from './registry.js';
import { $, esc, uid, debounce } from './util.js';
import { renderHome } from './pages/home.js';
import { renderPreferences } from './pages/preferences.js';
import { applyPrefs, loadPrefs } from './preferences.js';
import * as media from './pages/media.js';
import * as image from './pages/image.js';
import * as data from './pages/data.js';
import * as devtools from './pages/devtools.js';
import * as system from './pages/system.js';

const PAGES = { home: renderHome, settings: renderPreferences, ...media, ...image, ...data, ...devtools, ...system };

const tauri = window.__TAURI__;
const core = tauri?.core;

const view = $('#view');
const pageTitle = $('#pageTitle');
const pageSubtitle = $('#pageSubtitle');
const topActions = $('#topActions');
const nav = $('#nav');
const searchInput = $('#toolSearch');
const statusPills = $('#statusPills');
const jobPanel = $('#jobPanel');
const jobLabel = $('#jobLabel');
const jobPct = $('#jobPct');
const jobBar = $('#jobBar');
const jobMsg = $('#jobMsg');
const jobs = new Map();
let jobHideTimer = null;

const state = { route: 'home', drop: null, query: '' };

// ---------- tiny helpers ----------
function toast(message, type = 'info', ms = 3200) {
  const el = document.createElement('div');
  el.className = `toast ${type}`;
  el.innerHTML = `<span class="t-dot"></span><span>${esc(message)}</span>`;
  $('#toasts').appendChild(el);
  setTimeout(() => {
    el.classList.add('out');
    setTimeout(() => el.remove(), 220);
  }, ms);
}

async function invoke(cmd, args = {}) {
  if (!core) throw new Error('This interface must be opened inside the Toolbox app (run `cargo tauri dev`).');
  return core.invoke(cmd, args);
}

async function call(cmd, args = {}) {
  try {
    return await invoke(cmd, args);
  } catch (err) {
    const msg = typeof err === 'string' ? err : err?.message || String(err);
    toast(msg, 'err', 5200);
    throw err;
  }
}

async function copy(text) {
  if (text == null || text === '') return;
  try {
    if (core) await invoke('copy_text', { text: String(text) });
    else await navigator.clipboard.writeText(String(text));
    toast('Copied to clipboard', 'ok', 1600);
  } catch (err) {
    toast('Could not copy: ' + (err?.message || err), 'err');
  }
}

const pickFiles = (title, filters, multiple = true) =>
  invoke('pick_files', { title: title || 'Choose files', filters: filters || [], multiple }).catch((e) => {
    toast(typeof e === 'string' ? e : e?.message || String(e), 'err');
    return [];
  });

const pickFolder = (title) =>
  invoke('pick_folder', { title: title || 'Choose a folder' }).catch((e) => {
    toast(typeof e === 'string' ? e : e?.message || String(e), 'err');
    return null;
  });

const pickSave = (title, defaultName, filters) =>
  invoke('pick_save', { title: title || 'Save as', defaultName: defaultName || '', filters: filters || [] }).catch((e) => {
    toast(typeof e === 'string' ? e : e?.message || String(e), 'err');
    return null;
  });

const openPath = (path) =>
  invoke('open_path', { path }).catch((e) => toast(typeof e === 'string' ? e : e?.message || String(e), 'err'));

const onDrop = (fn) => {
  state.drop = fn;
};

async function busy(btn, fn) {
  if (btn) {
    btn.classList.add('busy');
    btn.disabled = true;
  }
  try {
    return await fn();
  } finally {
    if (btn) {
      btn.classList.remove('busy');
      btn.disabled = false;
    }
  }
}

function startJob(id, label) {
  clearTimeout(jobHideTimer);
  jobs.set(id, { label, fraction: 0, message: 'Starting…' });
  showJob(id);
}

function endJob(id) {
  jobs.delete(id);
  if (!jobs.size) {
    jobHideTimer = setTimeout(() => jobPanel.classList.add('hidden'), 900);
  } else {
    showJob([...jobs.keys()].pop());
  }
}

function showJob(id) {
  const job = jobs.get(id);
  if (!job) return;
  jobPanel.classList.remove('hidden');
  jobLabel.textContent = job.label;
  const frac = Math.max(0, Math.min(1, job.fraction || 0));
  jobBar.style.width = frac > 0 ? `${Math.round(frac * 100)}%` : '35%';
  jobBar.parentElement.classList.toggle('indeterminate', frac <= 0);
  jobPct.textContent = frac > 0 ? `${Math.round(frac * 100)}%` : '';
  jobMsg.textContent = job.message || '';
}

const ctx = {
  invoke,
  call,
  toast,
  copy,
  pickFiles,
  pickFolder,
  pickSave,
  openPath,
  busy,
  onDrop,
  startJob,
  endJob,
  listen: (name, cb) => tauri?.event?.listen(name, cb) ?? Promise.resolve(() => {}),
  go: (route) => {
    location.hash = `#/${route === 'home' ? 'home' : `tool/${route}`}`;
  },
  isTauri: Boolean(core),
};

// ---------- sidebar ----------
function renderNav(query = '') {
  const q = query.trim().toLowerCase();
  const match = (t) =>
    !q ||
    t.title.toLowerCase().includes(q) ||
    t.sub.toLowerCase().includes(q) ||
    t.keywords.includes(q) ||
    t.group.toLowerCase().includes(q);
  let html = '';
  let count = 0;
  const pins = loadPrefs().pins.map((id) => toolById[id]).filter((t) => t && match(t));
  if (pins.length) {
    html += `<div class="nav-group"><div class="nav-label">Pinned</div>`;
    for (const t of pins) html += `<button class="nav-item${state.route === t.id ? ' active' : ''}" data-tool="${t.id}" type="button" title="${esc(t.sub)}">${ICON[t.icon]}<span>${esc(t.title)}</span></button>`;
    html += '</div>';
  }
  for (const group of GROUPS) {
    const items = TOOLS.filter((t) => t.group === group && match(t));
    if (!items.length) continue;
    count += items.length;
    html += `<div class="nav-group"><div class="nav-label">${esc(group)}</div>`;
    for (const t of items) {
      html += `<button class="nav-item${state.route === t.id ? ' active' : ''}" data-tool="${t.id}" type="button" title="${esc(t.sub)}">${ICON[t.icon]}<span>${esc(t.title)}</span></button>`;
    }
    html += '</div>';
  }
  if (!count) html = '<p class="hint" style="padding:14px 10px">No tools match that search.</p>';
  nav.innerHTML = html;
  nav.querySelectorAll('.nav-item').forEach((btn) =>
    btn.addEventListener('click', () => ctx.go(btn.dataset.tool))
  );
}

function updateNavActive() {
  nav.querySelectorAll('.nav-item').forEach((btn) =>
    btn.classList.toggle('active', btn.dataset.tool === state.route)
  );
  $('#openSettings').classList.toggle('active', state.route === 'settings');
}

window.addEventListener('toolbox-prefs-change', () => renderNav(state.query));

searchInput.addEventListener(
  'input',
  debounce(() => {
    state.query = searchInput.value;
    renderNav(state.query);
  }, 90)
);
searchInput.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') {
    searchInput.value = '';
    state.query = '';
    renderNav('');
    searchInput.blur();
  }
  if (e.key === 'Enter') {
    const first = nav.querySelector('.nav-item');
    if (first) {
      ctx.go(first.dataset.tool);
      searchInput.blur();
    }
  }
});

async function loadStatus() {
  if (!core) {
    statusPills.innerHTML = '<span class="pill off"><span class="dot"></span>preview mode</span>';
    return;
  }
  try {
    const s = await invoke('tool_status');
    const pills = [
      { label: 'ffmpeg', on: s.ffmpeg, title: s.ffmpeg ? 'ffmpeg found — media tools ready' : 'ffmpeg not found — install it to enable media tools' },
      { label: 'yt-dlp', on: s.ytdlp, title: s.ytdlp ? 'yt-dlp found — YouTube downloads ready' : 'yt-dlp not found — needed for YouTube downloads' },
      { label: 'OBS', on: s.obs, title: s.obs ? 'OBS found' : 'OBS not found — Stream Setup can still launch scripts and apps' },
    ];
    statusPills.innerHTML = pills
      .map((p) => `<span class="pill ${p.on ? '' : 'off'}" title="${esc(p.title)}"><span class="dot"></span>${esc(p.label)}</span>`)
      .join('');
  } catch {
    statusPills.innerHTML = '';
  }
}

// ---------- routing ----------
function routeFromHash() {
  const raw = location.hash.replace(/^#\/?/, '');
  if (!raw || raw === 'home') return 'home';
  if (raw.startsWith('tool/')) {
    const id = raw.slice(5).split(/[?/]/)[0];
    return PAGES[id] ? id : 'home';
  }
  if (raw === 'settings') return 'settings';
  return 'home';
}

async function renderRoute() {
  const id = routeFromHash();
  state.route = id;
  state.drop = null;
  const meta = id === 'home' || id === 'settings' ? null : toolById[id];
  pageTitle.textContent = id === 'settings' ? 'Customize' : meta ? meta.title : 'Home';
  pageSubtitle.textContent = id === 'settings' ? 'Make Toolbox fit the way you work.' : meta ? meta.sub : '';
  topActions.innerHTML = '';
  updateNavActive();
  view.innerHTML = '';
  view.scrollTop = 0;
  document.title = id === 'settings' ? 'Customize · Toolbox' : meta ? `${meta.title} · Toolbox` : 'Toolbox';
  try {
    await PAGES[id](view, ctx);
  } catch (err) {
    console.error(err);
    view.innerHTML = `<div class="card"><p class="hint err">Could not open this tool: ${esc(err?.message || err)}</p></div>`;
  }
}

window.addEventListener('hashchange', renderRoute);

// ---------- drag & drop from the OS ----------
try {
  const wv = tauri?.webview?.getCurrentWebview?.();
  if (wv?.onDragDropEvent) {
    wv.onDragDropEvent((event) => {
      const p = event?.payload;
      if (!p) return;
      if (p.type === 'over' || p.type === 'enter') {
        document.querySelectorAll('.drop').forEach((el) => el.classList.add('over'));
      } else if (p.type === 'drop') {
        document.querySelectorAll('.drop').forEach((el) => el.classList.remove('over'));
        if (state.drop) state.drop(p.paths || []);
      } else {
        document.querySelectorAll('.drop').forEach((el) => el.classList.remove('over'));
      }
    });
  }
} catch (err) {
  console.warn('drag & drop unavailable:', err);
}

// ---------- job events ----------
if (tauri?.event?.listen) {
  tauri.event.listen('job', (event) => {
    const p = event?.payload;
    if (!p?.id) return;
    if (!jobs.has(p.id)) jobs.set(p.id, { label: 'Working…', fraction: 0, message: '' });
    const job = jobs.get(p.id);
    job.fraction = Number(p.fraction) || 0;
    job.message = p.message || '';
    showJob(p.id);
  });
}

// ---------- Ctrl+K command palette ----------
const palette = $('#palette');
const paletteInput = $('#paletteInput');
const paletteList = $('#paletteList');
let paletteSel = 0;
let paletteItems = [];

function renderPalette(query = '') {
  const q = query.trim().toLowerCase();
  paletteItems = TOOLS.filter(
    (t) => !q || t.title.toLowerCase().includes(q) || t.sub.toLowerCase().includes(q) || t.keywords.includes(q) || t.group.toLowerCase().includes(q)
  );
  paletteSel = Math.min(paletteSel, Math.max(0, paletteItems.length - 1));
  if (!paletteItems.length) {
    paletteList.innerHTML = '<div class="palette-empty">Nothing matches that.</div>';
    return;
  }
  paletteList.innerHTML = paletteItems
    .map(
      (t, i) =>
        `<button class="palette-item${i === paletteSel ? ' sel' : ''}" data-i="${i}" type="button" role="option" aria-selected="${i === paletteSel}">${ICON[t.icon]}<span>${esc(t.title)}</span><span class="p-group">${esc(t.group)}</span></button>`
    )
    .join('');
  paletteList.querySelectorAll('.palette-item').forEach((btn) =>
    btn.addEventListener('click', () => {
      closePalette();
      ctx.go(paletteItems[Number(btn.dataset.i)].id);
    })
  );
  const sel = paletteList.querySelector('.palette-item.sel');
  if (sel) sel.scrollIntoView({ block: 'nearest' });
}

function openPalette() {
  palette.classList.remove('hidden');
  paletteInput.value = '';
  paletteSel = 0;
  renderPalette('');
  setTimeout(() => paletteInput.focus(), 20);
}

function closePalette() {
  palette.classList.add('hidden');
}

paletteInput.addEventListener('input', () => {
  paletteSel = 0;
  renderPalette(paletteInput.value);
});
paletteInput.addEventListener('keydown', (e) => {
  if (e.key === 'ArrowDown') {
    e.preventDefault();
    paletteSel = Math.min(paletteItems.length - 1, paletteSel + 1);
    renderPalette(paletteInput.value);
  } else if (e.key === 'ArrowUp') {
    e.preventDefault();
    paletteSel = Math.max(0, paletteSel - 1);
    renderPalette(paletteInput.value);
  } else if (e.key === 'Enter') {
    e.preventDefault();
    const t = paletteItems[paletteSel];
    if (t) {
      closePalette();
      ctx.go(t.id);
    }
  } else if (e.key === 'Escape') {
    closePalette();
  }
});
palette.addEventListener('mousedown', (e) => {
  if (e.target === palette) closePalette();
});

document.addEventListener('keydown', (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    if (palette.classList.contains('hidden')) openPalette();
    else closePalette();
    return;
  }
  if (e.key === 'Escape' && !palette.classList.contains('hidden')) closePalette();
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f' && document.activeElement?.tagName !== 'INPUT' && document.activeElement?.tagName !== 'TEXTAREA') {
    e.preventDefault();
    searchInput.focus();
    searchInput.select();
  }
});

$('#brandLink').addEventListener('click', (e) => {
  e.preventDefault();
  ctx.go('home');
});

$('#openSettings').addEventListener('click', () => ctx.go('settings'));

// ---------- boot ----------
(async function boot() {
  applyPrefs(loadPrefs());
  renderNav('');
  await renderRoute();
  loadStatus();
  // Refresh tool pills when a page changes (e.g. first use after installing ffmpeg).
  window.addEventListener('hashchange', () => setTimeout(loadStatus, 400));
})();

export { uid };
