// Shared frontend helpers used by every page.

export const $ = (sel, root = document) => root.querySelector(sel);
export const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

export function esc(value) {
  return String(value ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

export function basename(path) {
  if (!path) return '';
  const parts = String(path).split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export function dirOf(path) {
  const s = String(path || '');
  const i = Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'));
  return i >= 0 ? s.slice(0, i) : '';
}

export function stem(path) {
  const b = basename(path);
  const i = b.lastIndexOf('.');
  return i > 0 ? b.slice(0, i) : b;
}

export function extOf(path) {
  const b = basename(path);
  const i = b.lastIndexOf('.');
  return i >= 0 ? b.slice(i + 1).toLowerCase() : '';
}

export function joinPath(dir, name) {
  if (!dir) return name;
  const sep = dir.includes('\\') && !dir.includes('/') ? '\\' : '/';
  return dir.replace(/[\\/]+$/, '') + sep + name;
}

export function fmtBytes(n) {
  n = Number(n) || 0;
  if (n < 1024) return `${n} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let i = -1;
  do {
    n /= 1024;
    i += 1;
  } while (n >= 1024 && i < units.length - 1);
  return `${n.toFixed(n >= 100 ? 0 : n >= 10 ? 1 : 2)} ${units[i]}`;
}

export function fmtDuration(seconds) {
  const s = Math.max(0, Math.round(Number(seconds) || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(sec).padStart(2, '0')}` : `${m}:${String(sec).padStart(2, '0')}`;
}

export function debounce(fn, ms = 180) {
  let t;
  return (...args) => {
    clearTimeout(t);
    t = setTimeout(() => fn(...args), ms);
  };
}

export function clamp(v, lo, hi) {
  return Math.min(hi, Math.max(lo, v));
}

export function uid(prefix = 'job') {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
}

export function rgbToHex([r, g, b]) {
  return '#' + [r, g, b].map((v) => Math.round(v).toString(16).padStart(2, '0')).join('');
}

export function hexToRgb(hex) {
  let h = String(hex).replace('#', '').trim();
  if (h.length === 3) h = h.split('').map((c) => c + c).join('');
  const n = parseInt(h, 16);
  if (Number.isNaN(n) || h.length !== 6) return [255, 255, 255];
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

export function rgbToHsl(r, g, b) {
  r /= 255; g /= 255; b /= 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b);
  let h = 0, s = 0;
  const l = (max + min) / 2;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h /= 6;
  }
  return [Math.round(h * 360), Math.round(s * 100), Math.round(l * 100)];
}

// Common file-picker filters: [label, ext, ext, ...]
export const FILTERS = {
  images: ['Images', 'png', 'jpg', 'jpeg', 'webp', 'bmp', 'tif', 'tiff', 'gif', 'ico', 'tga'],
  media: ['Audio / video', 'mp3', 'wav', 'flac', 'ogg', 'opus', 'm4a', 'aac', 'aiff', 'mp4', 'webm', 'mkv', 'mov', 'avi'],
  audio: ['Audio', 'mp3', 'wav', 'flac', 'ogg', 'opus', 'm4a', 'aac', 'aiff'],
  video: ['Video', 'mp4', 'webm', 'mkv', 'mov', 'avi', 'gif'],
  archives: ['Archives', 'zip', 'tar', 'gz', 'tgz', 'bz2', 'xz'],
  all: ['All files', '*'],
};

export function fileRow(name, meta = '', { ok = false, err = false, onRemove = null } = {}) {
  const row = document.createElement('div');
  row.className = `file-item${ok ? ' ok' : ''}${err ? ' err' : ''}`;
  row.innerHTML = `<span class="fname" title="${esc(name)}">${esc(name)}</span><span class="fmeta">${esc(meta)}</span>${
    onRemove ? '<button class="x" type="button" aria-label="Remove" title="Remove">×</button>' : ''
  }`;
  if (onRemove) row.querySelector('.x').addEventListener('click', onRemove);
  return row;
}

export function renderFileList(container, items, { onRemove = null, empty = 'No files yet', showMeta = () => '' } = {}) {
  container.innerHTML = '';
  if (!items.length) {
    container.innerHTML = `<p class="hint">${esc(empty)}</p>`;
    return;
  }
  items.forEach((item, i) => {
    const path = typeof item === 'string' ? item : item.path;
    const meta = typeof item === 'string' ? showMeta(item) : item.meta || showMeta(path);
    const status = typeof item === 'string' ? {} : { ok: item.ok, err: item.err };
    container.appendChild(fileRow(basename(path), meta, { ...status, onRemove: onRemove ? () => onRemove(i) : null }));
  });
}

// Simple output-dir chooser shared by batch tools.
export function outputRow(ctx, { label = 'Save to', value = '' } = {}) {
  return `
    <div class="field">
      <label>${esc(label)}</label>
      <div class="row" style="flex-wrap:nowrap">
        <input type="text" class="out-dir grow" placeholder="Same folder as the source" value="${esc(value)}" />
        <button class="btn small pick-out" type="button">Choose…</button>
      </div>
    </div>`;
}

export function setRangeFill(input) {
  const min = Number(input.min || 0), max = Number(input.max || 100);
  const pct = max > min ? ((Number(input.value) - min) / (max - min)) * 100 : 0;
  input.style.setProperty('--fill', `${pct}%`);
}

export function wireRanges(root) {
  $$('input[type="range"]', root).forEach((r) => {
    setRangeFill(r);
    r.addEventListener('input', () => setRangeFill(r));
  });
}
