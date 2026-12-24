// Image pages: Image Effects, QR Code Maker, Background Remover,
// Palette Extractor and Colour Picker.

import {
  $, $$, esc, basename, dirOf, stem, extOf, joinPath, uid, debounce, wireRanges, setRangeFill,
  renderFileList, FILTERS, rgbToHex, hexToRgb, rgbToHsl,
} from '../util.js';
import { ICON } from '../registry.js';
import { rememberTool } from './home.js';

function dropZone(title, hint, id) {
  return `
    <button class="drop" id="${id}" type="button">
      <span class="drop-icon">${ICON.effects}</span>
      <span><strong>${esc(title)}</strong><span>${esc(hint)}</span></span>
    </button>`;
}

function placeholder(text, icon = ICON.effects) {
  return `<div class="placeholder">${icon}<span>${esc(text)}</span></div>`;
}

function slidersHtml(defs, settings) {
  return defs
    .map(
      (d) => `
      <div class="slider-row">
        <div class="top"><span>${esc(d.label)}</span><b data-val="${d.key}">${d.fmt(settings[d.key] ?? d.min)}</b></div>
        <input type="range" data-key="${d.key}" min="${d.min}" max="${d.max}" step="${d.step}" value="${settings[d.key] ?? d.min}" aria-label="${esc(d.label)}" />
      </div>`
    )
    .join('');
}

// =====================================================================
// Image Effects
// =====================================================================
export async function effects(root, ctx) {
  const meta = await ctx.call('effects_meta');
  const metaPresets = (meta.presets || []).map((p) => (Array.isArray(p) ? { name: p[0], settings: p[1] } : p));
  const palettes = (meta.palettes || []).map((p) => (Array.isArray(p) ? { key: p[0], label: p[1] } : p));
  const DEFAULTS = meta.defaults || {};
  const USER_KEY = 'toolbox.effectPresets';
  const state = { src: '', settings: { ...DEFAULTS }, previewUrl: '', outPath: '' };
  let previewSeq = 0;

  const SLIDERS = [
    { key: 'blur', label: 'Blur', min: 0, max: 20, step: 0.1, fmt: (v) => Number(v).toFixed(1) },
    { key: 'pixelate', label: 'Pixelate (block size)', min: 0, max: 80, step: 1, fmt: (v) => String(Math.round(v)) },
    { key: 'scanlines', label: 'CRT scanlines', min: 0, max: 1, step: 0.01, fmt: (v) => `${Math.round(v * 100)}%` },
    { key: 'chromatic', label: 'Chromatic aberration', min: 0, max: 24, step: 0.1, fmt: (v) => Number(v).toFixed(1) },
    { key: 'vhs', label: 'VHS wobble / colour bleed', min: 0, max: 1, step: 0.01, fmt: (v) => `${Math.round(v * 100)}%` },
    { key: 'glitch', label: 'Glitch', min: 0, max: 1, step: 0.01, fmt: (v) => `${Math.round(v * 100)}%` },
    { key: 'vignette', label: 'Vignette', min: 0, max: 1, step: 0.01, fmt: (v) => `${Math.round(v * 100)}%` },
    { key: 'grain', label: 'Film grain', min: 0, max: 1, step: 0.01, fmt: (v) => `${Math.round(v * 100)}%` },
  ];

  root.innerHTML = `
    <div class="page">
      <div class="grid-2 wide-left">
        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">1</span> Image</div>
            <div id="fxDrop"></div>
            <div class="row" style="flex-wrap:nowrap">
              <input type="text" id="fxSrc" class="grow" placeholder="No image chosen" readonly />
              <button class="btn small" id="pickFx" type="button">Choose image…</button>
            </div>
          </div>
          <div class="card">
            <div class="card-head">
              <div class="card-title"><span class="num">2</span> Preview</div>
              <span class="badge" id="fxStatus" hidden>Rendering…</span>
            </div>
            <div class="preview-box" id="fxPreview">${placeholder('Open an image to see the effects live', ICON.effects)}</div>
            <div class="row">
              <button class="btn primary" id="fxSave" type="button" disabled>Save result…</button>
              <button class="btn" id="fxBatch" type="button" disabled>Apply to whole folder…</button>
              <button class="btn ghost small" id="fxReset" type="button">Reset sliders</button>
            </div>
            <div id="fxOut" class="result-box" hidden></div>
          </div>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">3</span> Presets</div>
            <div class="field">
              <label for="fxPresetSelect">Start from a preset</label>
              <select id="fxPresetSelect"></select>
            </div>
            <div class="row">
              <input type="text" id="fxPresetName" class="grow" placeholder="Save current look as…" />
              <button class="btn small" id="fxPresetSave" type="button">Save</button>
              <button class="btn small danger" id="fxPresetDelete" type="button">Delete</button>
            </div>
            <p class="hint">Built-in looks plus your own saved presets (stored on this device).</p>
          </div>
          <div class="card">
            <div class="card-title"><span class="num">4</span> Effect settings</div>
            <div class="field">
              <label for="fxPalette">Retro palette</label>
              <select id="fxPalette">${palettes.map((p) => `<option value="${esc(p.key)}">${esc(p.label)}</option>`).join('')}</select>
            </div>
            ${slidersHtml(SLIDERS, state.settings)}
            <div class="row spread">
              <span class="hint">Glitch pattern seed: <b class="mono" id="fxSeed">${DEFAULTS.glitch_seed ?? 7}</b></span>
              <button class="btn small" id="fxReroll" type="button">Reroll glitch</button>
            </div>
            <p class="hint">Blur, pixelate and chromatic amounts scale with image size so the look holds at any resolution.</p>
          </div>
        </div>
      </div>
    </div>`;

  const previewBox = $('#fxPreview', root);
  const statusBadge = $('#fxStatus', root);
  const saveBtn = $('#fxSave', root);
  const batchBtn = $('#fxBatch', root);
  const presetSel = $('#fxPresetSelect', root);
  const paletteSel = $('#fxPalette', root);

  const userPresets = () => {
    try {
      return JSON.parse(localStorage.getItem(USER_KEY) || '{}');
    } catch {
      return {};
    }
  };

  function loadPresetList(selectName = '') {
    const user = userPresets();
    const groups = [
      ['Custom', [['__custom__', 'Custom (current sliders)'], ['__defaults__', 'No effects (defaults)']]],
      ['Built-in', metaPresets.map((p) => [`builtin:${p.name}`, p.name])],
      ['Saved', Object.keys(user).sort().map((n) => [`user:${n}`, n])],
    ];
    presetSel.innerHTML = groups
      .filter(([, items]) => items.length)
      .map(([label, items]) => `<optgroup label="${esc(label)}">${items.map(([v, l]) => `<option value="${esc(v)}">${esc(l)}</option>`).join('')}</optgroup>`)
      .join('');
    const wanted = [...presetSel.options].find((o) => o.textContent === selectName || o.value === selectName);
    if (wanted) presetSel.value = wanted.value;
    $('#fxPresetDelete', root).disabled = !String(presetSel.value).startsWith('user:');
  }

  function applySettings(settings) {
    state.settings = { ...DEFAULTS, ...settings };
    SLIDERS.forEach((d) => {
      const input = $(`input[data-key="${d.key}"]`, root);
      input.value = state.settings[d.key] ?? d.min;
      setRangeFill(input);
      $(`[data-val="${d.key}"]`, root).textContent = d.fmt(Number(input.value));
    });
    paletteSel.value = state.settings.palette || 'none';
    $('#fxSeed', root).textContent = state.settings.glitch_seed ?? DEFAULTS.glitch_seed ?? 7;
    schedulePreview();
  }

  const schedulePreview = debounce(async () => {
    if (!state.src) return;
    const seq = ++previewSeq;
    statusBadge.hidden = false;
    try {
      const url = await ctx.invoke('effects_preview', { path: state.src, settings: state.settings, maxWidth: 900 });
      if (seq !== previewSeq) return;
      state.previewUrl = url;
      previewBox.innerHTML = `<img src="${url}" alt="Effect preview" />`;
    } catch (err) {
      if (seq === previewSeq) {
        ctx.toast(typeof err === 'string' ? err : err?.message || String(err), 'err');
      }
    } finally {
      if (seq === previewSeq) statusBadge.hidden = true;
    }
  }, 220);

  function setImage(path) {
    state.src = path;
    $('#fxSrc', root).value = path;
    saveBtn.disabled = false;
    batchBtn.disabled = false;
    $('#fxOut', root).hidden = true;
    schedulePreview();
  }

  async function chooseImage() {
    const paths = await ctx.pickFiles('Choose an image', [FILTERS.images], false);
    if (paths?.[0]) setImage(paths[0]);
  }

  const dropHost = $('#fxDrop', root);
  dropHost.innerHTML = dropZone('Drop an image here or click to browse', 'PNG, JPG, WebP, BMP or TIFF', 'fxDropZone');
  $('#fxDropZone', dropHost).addEventListener('click', chooseImage);
  $('#pickFx', root).addEventListener('click', chooseImage);
  ctx.onDrop((paths) => {
    const p = paths.find((x) => FILTERS.images.slice(1).includes(extOf(x)));
    if (p) setImage(p);
  });

  SLIDERS.forEach((d) => {
    const input = $(`input[data-key="${d.key}"]`, root);
    input.addEventListener('input', () => {
      setRangeFill(input);
      const v = Number(input.value);
      state.settings[d.key] = d.key === 'pixelate' ? Math.round(v) : v;
      $(`[data-val="${d.key}"]`, root).textContent = d.fmt(v);
      schedulePreview();
    });
  });
  paletteSel.addEventListener('change', () => {
    state.settings.palette = paletteSel.value;
    schedulePreview();
  });
  $('#fxReroll', root).addEventListener('click', () => {
    state.settings.glitch_seed = Math.floor(Math.random() * 99999) + 1;
    $('#fxSeed', root).textContent = state.settings.glitch_seed;
    schedulePreview();
  });
  $('#fxReset', root).addEventListener('click', () => applySettings({ ...DEFAULTS }));
  presetSel.addEventListener('change', () => {
    const v = presetSel.value;
    if (v === '__custom__') return;
    if (v === '__defaults__') {
      applySettings({ ...DEFAULTS });
      return;
    }
    if (v.startsWith('builtin:')) {
      const p = metaPresets.find((x) => x.name === v.slice(8));
      if (p) applySettings(p.settings);
    } else if (v.startsWith('user:')) {
      const p = userPresets()[v.slice(5)];
      if (p) applySettings(p);
    }
    $('#fxPresetDelete', root).disabled = !v.startsWith('user:');
  });
  $('#fxPresetSave', root).addEventListener('click', () => {
    const name = $('#fxPresetName', root).value.trim();
    if (!name) {
      ctx.toast('Give the preset a name first', 'info');
      return;
    }
    const user = userPresets();
    user[name] = { ...state.settings };
    try {
      localStorage.setItem(USER_KEY, JSON.stringify(user));
    } catch {
      ctx.toast('Could not save the preset (storage unavailable)', 'err');
      return;
    }
    $('#fxPresetName', root).value = '';
    loadPresetList(`user:${name}`);
    ctx.toast(`Preset “${name}” saved`, 'ok');
  });
  $('#fxPresetDelete', root).addEventListener('click', () => {
    const v = presetSel.value;
    if (!v.startsWith('user:')) return;
    const name = v.slice(5);
    const user = userPresets();
    delete user[name];
    localStorage.setItem(USER_KEY, JSON.stringify(user));
    loadPresetList('__custom__');
    ctx.toast(`Preset “${name}” deleted`, 'ok');
  });

  saveBtn.addEventListener('click', () =>
    ctx.busy(saveBtn, async () => {
      const ext = ['jpg', 'jpeg', 'webp'].includes(extOf(state.src)) ? extOf(state.src) : 'png';
      const filters = ext === 'jpg' || ext === 'jpeg' ? [['JPEG image', 'jpg', 'jpeg']] : ext === 'webp' ? [['WebP image', 'webp']] : [['PNG image', 'png']];
      const defaultName = `${stem(state.src)}-fx.${ext === 'jpeg' ? 'jpg' : ext}`;
      const out = await ctx.pickSave('Save result as', defaultName, filters);
      if (!out) return;
      try {
        const saved = await ctx.call('effects_save', { path: state.src, outPath: out, settings: state.settings });
        const box = $('#fxOut', root);
        box.hidden = false;
        box.innerHTML = `<div class="row spread"><span class="mono" style="word-break:break-all">${esc(saved)}</span><button class="btn small" id="fxOpenOut" type="button">Open folder</button></div>`;
        $('#fxOpenOut', box).addEventListener('click', () => ctx.openPath(dirOf(saved)));
        ctx.toast('Image saved', 'ok');
      } catch (err) {
        /* toast already shown */
      }
    })
  );

  batchBtn.addEventListener('click', () =>
    ctx.busy(batchBtn, async () => {
      const folder = await ctx.pickFolder('Choose a folder of images');
      if (!folder) return;
      const outDir = await ctx.pickFolder('Choose where to save the processed images');
      if (!outDir) return;
      const jobId = uid('fx');
      ctx.startJob(jobId, 'Applying effects to folder…');
      try {
        const results = await ctx.call('effects_batch', { jobId, folder, outDir, settings: state.settings, overwrite: false });
        const ok = results.filter((r) => r.ok).length;
        const bad = results.length - ok;
        const box = $('#fxOut', root);
        box.hidden = false;
        box.innerHTML = `<pre class="log">${results
          .map((r) => (r.ok ? `<span class="ok">✓</span> ${esc(basename(r.src))} → ${esc(basename(r.dst))}` : `<span class="err">✗</span> ${esc(basename(r.src))}  ${esc(r.error || 'failed')}`))
          .join('\n')}</pre>`;
        ctx.toast(`${ok} image${ok === 1 ? '' : 's'} saved${bad ? `, ${bad} failed` : ''}`, bad ? 'info' : 'ok');
      } catch (err) {
        /* toast already shown */
      } finally {
        ctx.endJob(jobId);
      }
    })
  );

  loadPresetList('builtin:' + (metaPresets[0]?.name || ''));
  applySettings({ ...DEFAULTS });
  wireRanges(root);
  rememberTool('effects');
}

// =====================================================================
// QR Code Maker
// =====================================================================
export async function qr(root, ctx) {
  const state = { text: 'https://example.com', ecc: 'M', size: 512, quiet_zone: 4, fg: '#111827', bg: '#ffffff', dataUrl: '' };
  let seq = 0;

  root.innerHTML = `
    <div class="page">
      <div class="grid-2">
        <div class="card">
          <div class="card-title"><span class="num">1</span> Content &amp; colours</div>
          <div class="field">
            <label for="qrText">Text or URL</label>
            <textarea id="qrText" class="mono" rows="3" spellcheck="false" placeholder="https://…">${esc(state.text)}</textarea>
          </div>
          <div class="grid-2">
            <div class="field">
              <label for="qrEcc">Error correction</label>
              <select id="qrEcc">
                <option value="L">L — 7% recovery</option>
                <option value="M" selected>M — 15% recovery</option>
                <option value="Q">Q — 25% recovery</option>
                <option value="H">H — 30% recovery</option>
              </select>
            </div>
            <div class="field">
              <label for="qrSize">Image size</label>
              <select id="qrSize">
                ${[256, 384, 512, 768, 1024, 1536].map((s) => `<option value="${s}"${s === state.size ? ' selected' : ''}>${s} × ${s} px</option>`).join('')}
              </select>
            </div>
          </div>
          <div class="slider-row">
            <div class="top"><span>Quiet zone</span><b id="qrZoneVal">4 modules</b></div>
            <input type="range" id="qrZone" min="0" max="10" step="1" value="4" />
          </div>
          <div class="grid-2">
            <div class="field">
              <label for="qrFgText">Foreground</label>
              <div class="color-input">
                <input type="color" id="qrFg" value="${state.fg}" aria-label="Foreground colour" />
                <input type="text" id="qrFgText" class="mono" value="${state.fg}" spellcheck="false" maxlength="7" />
              </div>
            </div>
            <div class="field">
              <label for="qrBgText">Background</label>
              <div class="color-input">
                <input type="color" id="qrBg" value="${state.bg}" aria-label="Background colour" />
                <input type="text" id="qrBgText" class="mono" value="${state.bg}" spellcheck="false" maxlength="7" />
              </div>
            </div>
          </div>
          <p class="hint">Keep strong contrast between foreground and background so phones can read it quickly.</p>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-head">
              <div class="card-title"><span class="num">2</span> Preview</div>
              <span class="badge" id="qrBadge" hidden>Rendering…</span>
            </div>
            <div class="preview-box checker" id="qrPreview" style="min-height:300px">${placeholder('Your QR code will appear here', ICON.qr)}</div>
            <div class="row">
              <button class="btn primary" id="qrSave" type="button" disabled>Save PNG…</button>
              <button class="btn" id="qrCopyImg" type="button" disabled>Copy image</button>
            </div>
            <div id="qrOut" class="result-box" hidden></div>
          </div>
        </div>
      </div>
    </div>`;

  const previewBox = $('#qrPreview', root);
  const badge = $('#qrBadge', root);
  const saveBtn = $('#qrSave', root);
  const copyBtn = $('#qrCopyImg', root);
  const textInput = $('#qrText', root);

  const opts = () => ({
    text: state.text, ecc: state.ecc, size: state.size, quiet_zone: state.quiet_zone, fg: state.fg, bg: state.bg,
  });

  async function renderNow() {
    const s = ++seq;
    badge.hidden = false;
    if (!state.text.trim()) {
      previewBox.innerHTML = placeholder('Type something to encode', ICON.qr);
      saveBtn.disabled = true;
      copyBtn.disabled = true;
      badge.hidden = true;
      return;
    }
    try {
      const url = await ctx.invoke('qr_make', { opts: opts(), outPath: null });
      if (s !== seq) return;
      state.dataUrl = url;
      previewBox.innerHTML = `<img src="${url}" alt="QR code preview" style="max-height:360px;image-rendering:pixelated" />`;
      saveBtn.disabled = false;
      copyBtn.disabled = false;
      $('#qrOut', root).hidden = true;
    } catch (err) {
      if (s === seq) {
        previewBox.innerHTML = placeholder(typeof err === 'string' ? err : err?.message || String(err), ICON.qr);
        saveBtn.disabled = true;
        copyBtn.disabled = true;
      }
    } finally {
      if (s === seq) badge.hidden = true;
    }
  }
  const schedule = debounce(renderNow, 220);

  function bindColor(colorId, textId, key) {
    const color = $(colorId, root), text = $(textId, root);
    color.addEventListener('input', () => {
      state[key] = color.value;
      text.value = color.value;
      schedule();
    });
    text.addEventListener('input', () => {
      const v = text.value.trim();
      if (/^#[0-9a-fA-F]{6}$/.test(v)) {
        state[key] = v.toLowerCase();
        color.value = state[key];
        schedule();
      }
    });
  }
  bindColor('#qrFg', '#qrFgText', 'fg');
  bindColor('#qrBg', '#qrBgText', 'bg');

  textInput.addEventListener('input', () => {
    state.text = textInput.value;
    schedule();
  });
  $('#qrEcc', root).addEventListener('change', (e) => {
    state.ecc = e.target.value;
    schedule();
  });
  $('#qrSize', root).addEventListener('change', (e) => {
    state.size = Number(e.target.value);
    schedule();
  });
  const zone = $('#qrZone', root);
  zone.addEventListener('input', () => {
    state.quiet_zone = Number(zone.value);
    $('#qrZoneVal', root).textContent = `${zone.value} module${zone.value === '1' ? '' : 's'}`;
    schedule();
  });

  saveBtn.addEventListener('click', () =>
    ctx.busy(saveBtn, async () => {
      if (!state.text.trim()) return;
      const out = await ctx.pickSave('Save QR code as', 'qr-code.png', [['PNG image', 'png']]);
      if (!out) return;
      try {
        const saved = await ctx.call('qr_make', { opts: opts(), outPath: out });
        ctx.toast('QR code saved', 'ok');
        const box = $('#qrOut', root);
        box.hidden = false;
        box.innerHTML = `<span class="mono" style="word-break:break-all">${esc(out)}</span>`;
      } catch (err) {
        /* toast shown */
      }
    })
  );

  copyBtn.addEventListener('click', async () => {
    try {
      if (!state.dataUrl) return;
      const blob = await (await fetch(state.dataUrl)).blob();
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
      ctx.toast('QR image copied', 'ok');
    } catch {
      ctx.toast('Copying images is not supported in this webview — use Save PNG instead', 'info');
    }
  });

  renderNow();
  wireRanges(root);
  rememberTool('qr');
}

// =====================================================================
// Background Remover
// =====================================================================
export async function bgremove(root, ctx) {
  const state = { src: '', bg: [255, 255, 255], tolerance: 30, feather: 2, previewUrl: '' };
  let seq = 0;

  root.innerHTML = `
    <div class="page">
      <div class="grid-2 wide-left">
        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">1</span> Image</div>
            <div id="bgDrop"></div>
            <div class="row" style="flex-wrap:nowrap">
              <input type="text" id="bgSrc" class="grow" placeholder="No image chosen" readonly />
              <button class="btn small" id="pickBg" type="button">Choose image…</button>
            </div>
          </div>
          <div class="card">
            <div class="card-head">
              <div class="card-title"><span class="num">2</span> Preview <span class="hint" style="font-weight:400">— click the preview to sample a background colour</span></div>
              <span class="badge" id="bgBadge" hidden>Working…</span>
            </div>
            <div class="preview-box checker" id="bgPreview">${placeholder('Open an image with a plain or even background', ICON.bgremove)}</div>
          </div>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">3</span> Background colour</div>
            <div class="row">
              <span class="swatch" style="cursor:default"><span class="chip" id="bgChip"></span><span class="code" id="bgHex">#ffffff</span></span>
              <button class="btn small" id="bgAuto" type="button">Auto-detect</button>
              <label class="btn small" style="cursor:pointer">Pick colour<input type="color" id="bgColor" value="#ffffff" style="width:1px;height:1px;opacity:0;position:absolute" /></label>
            </div>
            <div class="slider-row">
              <div class="top"><span>Tolerance</span><b id="bgTolVal">30</b></div>
              <input type="range" id="bgTol" min="0" max="100" step="1" value="30" />
            </div>
            <div class="slider-row">
              <div class="top"><span>Edge feather</span><b id="bgFeatherVal">2 px</b></div>
              <input type="range" id="bgFeather" min="0" max="12" step="0.5" value="2" />
            </div>
            <button class="btn primary" id="bgSave" type="button" disabled>Save transparent PNG…</button>
            <div id="bgOut" class="result-box" hidden></div>
            <p class="hint">This is a colour-distance tool, not an AI cut-out: it shines on plain walls, skies and chroma-key backdrops.</p>
          </div>
        </div>
      </div>
    </div>`;

  const previewBox = $('#bgPreview', root);
  const badge = $('#bgBadge', root);
  const saveBtn = $('#bgSave', root);
  const tol = $('#bgTol', root), feather = $('#bgFeather', root), colorInput = $('#bgColor', root);

  function syncBgUi() {
    const hex = rgbToHex(state.bg);
    $('#bgChip', root).style.background = hex;
    $('#bgHex', root).textContent = hex;
    colorInput.value = hex;
  }

  const schedule = debounce(renderPreview, 180);
  async function renderPreview() {
    if (!state.src) return;
    const s = ++seq;
    badge.hidden = false;
    try {
      const url = await ctx.invoke('bg_preview', { path: state.src, bg: state.bg, tolerance: state.tolerance, feather: state.feather, maxWidth: 1100 });
      if (s !== seq) return;
      state.previewUrl = url;
      previewBox.innerHTML = `<img src="${url}" alt="Background removed preview" style="cursor:crosshair" />`;
      previewBox.querySelector('img').addEventListener('click', sampleFromPreview);
    } catch (err) {
      if (s === seq) ctx.toast(typeof err === 'string' ? err : err?.message || String(err), 'err');
    } finally {
      if (s === seq) badge.hidden = true;
    }
  }

  function sampleFromPreview(e) {
    const img = e.currentTarget;
    const canvas = document.createElement('canvas');
    canvas.width = img.naturalWidth;
    canvas.height = img.naturalHeight;
    const c2d = canvas.getContext('2d', { willReadFrequently: true });
    c2d.drawImage(img, 0, 0);
    const rect = img.getBoundingClientRect();
    const x = Math.min(canvas.width - 1, Math.max(0, Math.floor(((e.clientX - rect.left) / rect.width) * canvas.width)));
    const y = Math.min(canvas.height - 1, Math.max(0, Math.floor(((e.clientY - rect.top) / rect.height) * canvas.height)));
    const d = c2d.getImageData(x, y, 1, 1).data;
    // A transparent pixel means the sampled spot is already removed; ignore it.
    if (d[3] < 16) return;
    state.bg = [d[0], d[1], d[2]];
    syncBgUi();
    schedule();
  }

  async function setImage(path) {
    state.src = path;
    $('#bgSrc', root).value = path;
    saveBtn.disabled = false;
    $('#bgOut', root).hidden = true;
    try {
      state.bg = await ctx.call('bg_auto_color', { path });
    } catch {
      state.bg = [255, 255, 255];
    }
    syncBgUi();
    renderPreview();
  }

  async function chooseImage() {
    const paths = await ctx.pickFiles('Choose an image', [FILTERS.images], false);
    if (paths?.[0]) setImage(paths[0]);
  }

  const dropHost = $('#bgDrop', root);
  dropHost.innerHTML = dropZone('Drop an image here or click to browse', 'Best results with a plain, even background', 'bgDropZone');
  $('#bgDropZone', dropHost).addEventListener('click', chooseImage);
  $('#pickBg', root).addEventListener('click', chooseImage);
  ctx.onDrop((paths) => {
    const p = paths.find((x) => FILTERS.images.slice(1).includes(extOf(x)));
    if (p) setImage(p);
  });

  colorInput.addEventListener('input', () => {
    state.bg = hexToRgb(colorInput.value);
    syncBgUi();
    schedule();
  });
  $('#bgAuto', root).addEventListener('click', async () => {
    if (!state.src) return;
    try {
      state.bg = await ctx.call('bg_auto_color', { path: state.src });
      syncBgUi();
      schedule();
    } catch {
      /* toast shown */
    }
  });
  tol.addEventListener('input', () => {
    state.tolerance = Number(tol.value);
    $('#bgTolVal', root).textContent = tol.value;
    schedule();
  });
  feather.addEventListener('input', () => {
    state.feather = Number(feather.value);
    $('#bgFeatherVal', root).textContent = `${feather.value} px`;
    schedule();
  });

  saveBtn.addEventListener('click', () =>
    ctx.busy(saveBtn, async () => {
      const out = await ctx.pickSave('Save transparent PNG as', `${stem(state.src)}-cutout.png`, [['PNG image', 'png']]);
      if (!out) return;
      try {
        const saved = await ctx.call('bg_save', { path: state.src, bg: state.bg, tolerance: state.tolerance, feather: state.feather, outPath: out });
        const box = $('#bgOut', root);
        box.hidden = false;
        box.innerHTML = `<div class="row spread"><span class="mono" style="word-break:break-all">${esc(saved)}</span><button class="btn small" id="bgOpen" type="button">Open folder</button></div>`;
        $('#bgOpen', box).addEventListener('click', () => ctx.openPath(dirOf(saved)));
        ctx.toast('Transparent PNG saved', 'ok');
      } catch (err) {
        /* toast shown */
      }
    })
  );

  syncBgUi();
  wireRanges(root);
  rememberTool('bgremove');
}

// =====================================================================
// Palette Extractor
// =====================================================================
export async function palette(root, ctx) {
  const state = { src: '', count: 6, swatches: [], previewUrl: '' };

  root.innerHTML = `
    <div class="page">
      <div class="grid-2">
        <div class="card">
          <div class="card-title"><span class="num">1</span> Image</div>
          <div id="palDrop"></div>
          <div class="row" style="flex-wrap:nowrap">
            <input type="text" id="palSrc" class="grow" placeholder="No image chosen" readonly />
            <button class="btn small" id="pickPal" type="button">Choose image…</button>
          </div>
          <div class="slider-row">
            <div class="top"><span>Number of colours</span><b id="palCountVal">6</b></div>
            <input type="range" id="palCount" min="2" max="12" step="1" value="6" />
          </div>
          <button class="btn primary" id="palRun" type="button" disabled>Extract palette</button>
          <div class="preview-box checker" id="palPreview" style="min-height:170px">${placeholder('The image will appear here', ICON.palette)}</div>
        </div>

        <div class="card">
          <div class="card-head">
            <div class="card-title"><span class="num">2</span> Colours</div>
            <button class="btn small" id="palCopyAll" type="button" disabled>Copy CSS</button>
          </div>
          <div class="swatches" id="palSwatches"><span class="hint">No colours yet — extract a palette to begin.</span></div>
          <p class="hint">Click a swatch to copy its HEX value. The CSS export includes variables and hex values.</p>
          <div id="palCss" class="log" hidden></div>
        </div>
      </div>
    </div>`;

  const swatchHost = $('#palSwatches', root);
  const runBtn = $('#palRun', root);
  const countInput = $('#palCount', root);

  function renderSwatches() {
    if (!state.swatches.length) {
      swatchHost.innerHTML = '<span class="hint">No colours yet — extract a palette to begin.</span>';
      return;
    }
    swatchHost.innerHTML = state.swatches
      .map(
        (s) => `<button class="swatch" type="button" data-hex="${esc(s.hex)}" title="Copy ${esc(s.hex)}">
          <span class="chip" style="background:${esc(s.hex)}"></span>
          <span><span class="code">${esc(s.hex.toUpperCase())}</span><br /><span class="share">${Math.round((s.share || 0) * 100)}% of pixels</span></span>
        </button>`
      )
      .join('');
    swatchHost.querySelectorAll('.swatch').forEach((b) => b.addEventListener('click', () => ctx.copy(b.dataset.hex.toUpperCase())));
  }

  async function setImage(path) {
    state.src = path;
    $('#palSrc', root).value = path;
    runBtn.disabled = false;
    $('#palCopyAll', root).disabled = true;
    state.swatches = [];
    renderSwatches();
    $('#palCss', root).hidden = true;
    try {
      const url = await ctx.call('open_image', { path, maxSize: 900 });
      $('#palPreview', root).innerHTML = `<img src="${url}" alt="Image preview" />`;
    } catch {
      /* ignore preview errors */
    }
  }

  async function chooseImage() {
    const paths = await ctx.pickFiles('Choose an image', [FILTERS.images], false);
    if (paths?.[0]) setImage(paths[0]);
  }

  const dropHost = $('#palDrop', root);
  dropHost.innerHTML = dropZone('Drop an image here or click to browse', 'PNG, JPG, WebP, BMP, TIFF or GIF', 'palDropZone');
  $('#palDropZone', dropHost).addEventListener('click', chooseImage);
  $('#pickPal', root).addEventListener('click', chooseImage);
  ctx.onDrop((paths) => {
    const p = paths.find((x) => FILTERS.images.slice(1).includes(extOf(x)));
    if (p) setImage(p);
  });

  countInput.addEventListener('input', () => {
    state.count = Number(countInput.value);
    $('#palCountVal', root).textContent = countInput.value;
  });

  runBtn.addEventListener('click', () =>
    ctx.busy(runBtn, async () => {
      if (!state.src) return;
      try {
        state.swatches = await ctx.call('palette_extract', { path: state.src, count: state.count });
        renderSwatches();
        $('#palCopyAll', root).disabled = !state.swatches.length;
        const css = `:root {\n${state.swatches.map((s, i) => `  --palette-${i + 1}: ${s.hex.toUpperCase()};`).join('\n')}\n}\n\n/* ${state.swatches.map((s) => s.hex.toUpperCase()).join(', ')} */`;
        $('#palCss', root).textContent = css;
        $('#palCss', root).hidden = true;
        $('#palCopyAll', root).onclick = () =>
          ctx.copy(`:root {\n${state.swatches.map((s, i) => `  --palette-${i + 1}: ${s.hex.toUpperCase()};`).join('\n')}\n}`);
        ctx.toast(`${state.swatches.length} colours extracted`, 'ok');
      } catch (err) {
        /* toast shown */
      }
    })
  );

  wireRanges(root);
  rememberTool('palette');
}

// =====================================================================
// Colour Picker
// =====================================================================
export async function colorpicker(root, ctx) {
  const HIST_KEY = 'toolbox.colors';
  const state = { hover: null, picked: null, pixels: null, width: 0, height: 0 };

  const history = () => {
    try {
      return JSON.parse(localStorage.getItem(HIST_KEY) || '[]').filter((h) => /^#[0-9a-f]{6}$/i.test(h));
    } catch {
      return [];
    }
  };

  root.innerHTML = `
    <div class="page">
      <div class="grid-2 wide-left">
        <div class="card">
          <div class="card-head">
            <div class="card-title"><span class="num">1</span> Image</div>
            <div class="row">
              <button class="btn small" id="cpPick" type="button">Choose image…</button>
              <button class="btn small" id="cpCapture" type="button">Capture screen</button>
            </div>
          </div>
          <div class="drop compact" id="cpDropZone" tabindex="0" role="button">
            <span class="drop-icon" style="width:32px;height:32px">${ICON.colorpicker}</span>
            <span><strong>Drop an image here</strong><span>Hover to inspect pixels, click to sample and copy.</span></span>
          </div>
          <div class="preview-box checker" id="cpPreview" style="min-height:300px">${placeholder('No image loaded yet', ICON.colorpicker)}</div>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">2</span> Colour under cursor</div>
            <div class="row" style="align-items:stretch">
              <div id="cpBig" style="width:74px;min-height:74px;border-radius:12px;border:1px solid rgba(255,255,255,.15);background:#1d2130;flex:none"></div>
              <div class="stack grow" style="gap:6px">
                <div class="kv"><span>HEX</span><b class="mono" id="cpHex">—</b></div>
                <div class="kv"><span>RGB</span><b class="mono" id="cpRgb">—</b></div>
                <div class="kv"><span>HSL</span><b class="mono" id="cpHsl">—</b></div>
              </div>
            </div>
            <div class="row">
              <button class="btn small" id="cpCopyHex" type="button" disabled>Copy HEX</button>
              <button class="btn small" id="cpCopyRgb" type="button" disabled>Copy RGB</button>
              <button class="btn small" id="cpCopyHsl" type="button" disabled>Copy HSL</button>
            </div>
            <p class="hint">Click the image to sample a colour into the history below.</p>
          </div>
          <div class="card">
            <div class="card-head">
              <div class="card-title"><span class="num">3</span> Recent colours</div>
              <button class="btn small ghost" id="cpClearHist" type="button">Clear</button>
            </div>
            <div class="history" id="cpHistory"></div>
            <p class="hint">Click a swatch to copy its HEX value.</p>
          </div>
        </div>
      </div>
    </div>`;

  const previewBox = $('#cpPreview', root);
  const big = $('#cpBig', root);

  function renderHistory() {
    const host = $('#cpHistory', root);
    const items = history();
    if (!items.length) {
      host.innerHTML = '<span class="hint">Picked colours will be kept here.</span>';
      return;
    }
    host.innerHTML = items
      .map((hex) => `<button type="button" style="background:${esc(hex)}" title="${esc(hex.toUpperCase())} — click to copy" aria-label="Copy ${esc(hex)}"></button>`)
      .join('');
    host.querySelectorAll('button').forEach((b) => b.addEventListener('click', () => ctx.copy(b.title.split(' ')[0])));
  }

  function remember(hex) {
    hex = hex.toLowerCase();
    const next = [hex, ...history().filter((h) => h !== hex)].slice(0, 18);
    try {
      localStorage.setItem(HIST_KEY, JSON.stringify(next));
    } catch {
      /* storage unavailable */
    }
    renderHistory();
  }

  function showColor(rgb, { picked = false } = {}) {
    const hex = rgbToHex(rgb);
    const hsl = rgbToHsl(rgb[0], rgb[1], rgb[2]);
    const hslText = `hsl(${hsl[0]}, ${hsl[1]}%, ${hsl[2]}%)`;
    big.style.background = hex;
    $('#cpHex', root).textContent = hex.toUpperCase();
    $('#cpRgb', root).textContent = `rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})`;
    $('#cpHsl', root).textContent = hslText;
    state.hover = { hex, rgb, hsl: hslText };
    ['#cpCopyHex', '#cpCopyRgb', '#cpCopyHsl'].forEach((id) => ($(id, root).disabled = false));
    if (picked) {
      remember(hex);
      ctx.toast(`${hex.toUpperCase()} sampled`, 'ok', 1400);
    }
  }

  function loadDataUrl(url) {
    const img = new Image();
    img.onload = () => {
      const canvas = document.createElement('canvas');
      canvas.width = img.naturalWidth;
      canvas.height = img.naturalHeight;
      const c2d = canvas.getContext('2d', { willReadFrequently: true });
      c2d.drawImage(img, 0, 0);
      state.width = canvas.width;
      state.height = canvas.height;
      try {
        state.pixels = c2d.getImageData(0, 0, canvas.width, canvas.height);
      } catch {
        state.pixels = null;
      }
      canvas.style.cursor = 'crosshair';
      canvas.style.maxHeight = '520px';
      canvas.setAttribute('aria-label', 'Image to sample colours from');
      previewBox.innerHTML = '';
      previewBox.appendChild(canvas);
      canvas.addEventListener('mousemove', (e) => {
        const p = pixelAt(canvas, e);
        if (p) showColor(p);
      });
      canvas.addEventListener('mouseleave', () => {
        state.hover = null;
      });
      canvas.addEventListener('click', (e) => {
        const p = pixelAt(canvas, e);
        if (p) showColor(p, { picked: true });
      });
    };
    img.onerror = () => {
      previewBox.innerHTML = placeholder('Could not display that image', ICON.colorpicker);
    };
    img.src = url;
  }

  function pixelAt(canvas, e) {
    if (!state.pixels) return null;
    const rect = canvas.getBoundingClientRect();
    const x = Math.min(state.width - 1, Math.max(0, Math.floor(((e.clientX - rect.left) / rect.width) * state.width)));
    const y = Math.min(state.height - 1, Math.max(0, Math.floor(((e.clientY - rect.top) / rect.height) * state.height)));
    const d = state.pixels.data;
    const i = (y * state.width + x) * 4;
    // Composite translucent pixels over the dark checkerboard so the shown colour matches what you see.
    const a = d[i + 3] / 255;
    const bg = 24;
    return [Math.round(d[i] * a + bg * (1 - a)), Math.round(d[i + 1] * a + bg * (1 - a)), Math.round(d[i + 2] * a + bg * (1 - a))];
  }

  async function loadPath(path) {
    try {
      const url = await ctx.call('open_image', { path, maxSize: 2400 });
      loadDataUrl(url);
    } catch {
      /* toast shown */
    }
  }

  async function chooseImage() {
    const paths = await ctx.pickFiles('Choose an image', [FILTERS.images], false);
    if (paths?.[0]) loadPath(paths[0]);
  }

  $('#cpPick', root).addEventListener('click', chooseImage);
  $('#cpDropZone', root).addEventListener('click', chooseImage);
  $('#cpDropZone', root).addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      chooseImage();
    }
  });
  ctx.onDrop((paths) => {
    const p = paths.find((x) => FILTERS.images.slice(1).includes(extOf(x)));
    if (p) loadPath(p);
  });

  $('#cpCapture', root).addEventListener('click', (e) =>
    ctx.busy(e.currentTarget, async () => {
      try {
        const url = await ctx.call('capture_screen');
        loadDataUrl(url);
        ctx.toast('Screen captured', 'ok', 1600);
      } catch (err) {
        /* toast shown with the list of attempted capture tools */
      }
    })
  );

  $('#cpCopyHex', root).addEventListener('click', () => state.hover && ctx.copy(state.hover.hex.toUpperCase()));
  $('#cpCopyRgb', root).addEventListener('click', () => state.hover && ctx.copy(`rgb(${state.hover.rgb.join(', ')})`));
  $('#cpCopyHsl', root).addEventListener('click', () => state.hover && ctx.copy(state.hover.hsl));
  $('#cpClearHist', root).addEventListener('click', () => {
    try {
      localStorage.removeItem(HIST_KEY);
    } catch {
      /* ignore */
    }
    renderHistory();
  });

  renderHistory();
  rememberTool('colorpicker');
}
