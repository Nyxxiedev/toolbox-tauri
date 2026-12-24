// Create-group pages: File Conversion, YouTube → MP4/MP3, GIF Maker,
// Voice Changer and Audio Clean-up.

import {
  $, $$, esc, basename, dirOf, stem, extOf, joinPath, uid, fmtDuration,
  renderFileList, FILTERS, debounce, wireRanges, setRangeFill, outputRow,
} from '../util.js';
import { ICON } from '../registry.js';
import { rememberTool } from './home.js';

const QUALITY = [
  ['high', 'High'],
  ['balanced', 'Balanced'],
  ['small', 'Small'],
];

function dropZone(title, hint, id = 'dropZone') {
  return `
    <button class="drop" id="${id}" type="button">
      <span class="drop-icon">${ICON.convert}</span>
      <span><strong>${esc(title)}</strong><span>${esc(hint)}</span></span>
    </button>`;
}

function categoryFilters(cat) {
  return [[cat.label, ...cat.exts]];
}

// =====================================================================
// File Conversion
// =====================================================================
export async function convert(root, ctx) {
  const spec = await ctx.call('convert_spec');
  const categories = spec.categories || [];
  const state = {
    category: categories[0]?.id || 'images',
    files: [],
    target: '',
    quality: 'balanced',
    outDir: '',
    overwrite: false,
    results: [],
  };
  const defaultTargets = { images: 'png', audio: 'mp3', video: 'mp4', documents: 'pdf', data: 'json' };
  const cat = (id = state.category) => categories.find((c) => c.id === id) || categories[0];

  root.innerHTML = `
    <div class="page">
      <div class="grid-2 wide-left">
        <div class="stack">
          <div class="card">
            <div class="card-head">
              <div class="card-title"><span class="num">1</span> Choose input</div>
              <div class="seg" id="catSeg" role="tablist" aria-label="File category">
                ${categories.map((c) => `<button type="button" data-cat="${c.id}" class="${c.id === state.category ? 'active' : ''}">${esc(c.label)}</button>`).join('')}
              </div>
            </div>
            <div id="dropHost"></div>
            <div class="row">
              <button class="btn small" id="addFiles" type="button">Add files</button>
              <button class="btn small" id="addFolder" type="button">Add whole folder</button>
              <button class="btn small ghost" id="clearFiles" type="button">Clear</button>
              <span class="hint grow" id="inputInfo" style="text-align:right"></span>
            </div>
            <div class="file-list" id="fileList"></div>
          </div>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">2</span> Convert to</div>
            <div class="field">
              <label for="targetSel">Output format</label>
              <select id="targetSel"></select>
            </div>
            <div class="field">
              <div class="field-label">Quality <span class="val" id="qualityNote"></span></div>
              <div class="seg" id="qualitySeg">
                ${QUALITY.map(([q, label]) => `<button type="button" data-q="${q}" class="${q === state.quality ? 'active' : ''}">${label}</button>`).join('')}
              </div>
            </div>
            ${outputRow(ctx, { label: 'Save to (optional)' })}
            <label class="check"><input type="checkbox" id="overwrite" /> Overwrite existing files (originals are never modified)</label>
            <button class="btn primary" id="runBtn" type="button" disabled>Convert</button>
            <p class="hint" id="runHint">Pick files to get started. Images are converted natively; audio, video and GIFs use ffmpeg.</p>
          </div>
        </div>
      </div>
      <div class="card" id="resultCard" hidden>
        <div class="card-head">
          <div class="card-title">Results</div>
          <button class="btn small" id="openOut" type="button" hidden>Open output folder</button>
        </div>
        <pre class="log" id="resultLog"></pre>
      </div>
    </div>`;

  const dropHost = $('#dropHost', root);
  const listEl = $('#fileList', root);
  const targetSel = $('#targetSel', root);
  const outInput = $('.out-dir', root);
  const runBtn = $('#runBtn', root);
  const runHint = $('#runHint', root);

  function renderDrop() {
    const c = cat();
    dropHost.innerHTML = dropZone(`Drop ${c.label.toLowerCase()} files here or click to browse`, 'You can add several at once — a whole folder is fine too');
    $('#dropZone', dropHost).addEventListener('click', addFiles);
    ctx.onDrop((paths) => addPaths(paths));
  }

  function validFiles() {
    const exts = new Set(cat().exts.map((e) => e.toLowerCase()));
    return state.files.filter((f) => exts.has(extOf(f)));
  }

  function refreshTargets() {
    const c = cat();
    const opts = c.targets.slice();
    targetSel.innerHTML = opts.map((t) => `<option value="${t}">${esc(targetLabel(t))}</option>`).join('');
    const preferred = defaultTargets[state.category];
    state.target = opts.includes(preferred) ? preferred : opts[0] || '';
    targetSel.value = state.target;
    $('#qualityNote', root).textContent = state.quality === 'high' ? 'best quality' : state.quality === 'small' ? 'smallest files' : 'good balance';
    targetSel.disabled = !opts.length;
  }

  function targetLabel(t) {
    const labels = {
      png: 'PNG image', jpg: 'JPG image', jpeg: 'JPEG image', webp: 'WebP image', bmp: 'BMP image', tiff: 'TIFF image', gif: 'GIF', ico: 'ICO icon', tga: 'TGA image',
      mp3: 'MP3 audio', wav: 'WAV audio', flac: 'FLAC audio', ogg: 'OGG audio', opus: 'Opus audio', m4a: 'M4A audio', aac: 'AAC audio', wma: 'WMA audio', aiff: 'AIFF audio',
      mp4: 'MP4 video', webm: 'WebM video', mkv: 'MKV video', mov: 'MOV video', avi: 'AVI video',
      pdf: 'PDF document', html: 'HTML document', json: 'JSON data', csv: 'CSV data', yaml: 'YAML data', tsv: 'TSV data',
    };
    return labels[t] || t.toUpperCase();
  }

  function filteredTargets() {
    const files = validFiles();
    const c = cat();
    const exts = new Set(files.map((f) => extOf(f)));
    if (exts.size !== 1) return c.targets;
    const only = [...exts][0];
    const norm = only === 'jpeg' ? 'jpg' : only === 'markdown' ? 'md' : only === 'htm' ? 'html' : only === 'yml' ? 'yaml' : only === 'tif' ? 'tiff' : only;
    return c.targets.filter((t) => t !== only && t !== norm);
  }

  function refreshTargetsFromFiles() {
    const opts = filteredTargets();
    const keep = opts.includes(state.target) ? state.target : (opts.includes(defaultTargets[state.category]) ? defaultTargets[state.category] : opts[0] || '');
    targetSel.innerHTML = opts.map((t) => `<option value="${t}">${esc(targetLabel(t))}</option>`).join('');
    state.target = keep;
    targetSel.value = keep;
    targetSel.disabled = !opts.length;
  }

  function renderList() {
    const files = state.files;
    const results = state.results;
    listEl.innerHTML = '';
    if (!files.length) {
      listEl.innerHTML = '<p class="hint">No files yet — drop some above or use the buttons.</p>';
    } else {
      const exts = new Set(cat().exts.map((e) => e.toLowerCase()));
      files.forEach((path, i) => {
        const bad = !exts.has(extOf(path));
        const res = results[i];
        const row = document.createElement('div');
        row.className = `file-item${bad ? ' err' : res ? (res.ok ? ' ok' : ' err') : ''}`;
        row.innerHTML = `<span class="fname" title="${esc(path)}">${esc(basename(path))}</span>
          <span class="fmeta">${bad ? 'wrong type' : res ? (res.ok ? '✓ ' + esc(basename(res.dst)) : esc(res.error || 'failed')) : esc(extOf(path).toUpperCase())}</span>
          <button class="x" type="button" title="Remove" aria-label="Remove">×</button>`;
        row.querySelector('.x').addEventListener('click', () => {
          state.files.splice(i, 1);
          state.results.splice(i, 1);
          renderList();
        });
        listEl.appendChild(row);
      });
    }
    const usable = validFiles().length;
    $('#inputInfo', root).textContent = files.length ? `${files.length} file${files.length > 1 ? 's' : ''}${usable !== files.length ? ` (${files.length - usable} wrong type)` : ''}` : '';
    runBtn.disabled = !usable || !state.target;
    refreshTargetsFromFiles();
  }

  function addPaths(paths) {
    const exts = new Set(cat().exts.map((e) => e.toLowerCase()));
    const incoming = paths.filter((p) => exts.has(extOf(p)));
    const skipped = paths.length - incoming.length;
    const fresh = incoming.filter((p) => !state.files.includes(p));
    state.files.push(...fresh);
    if (fresh.length) state.results = state.results.slice(0, state.files.length - fresh.length);
    if (skipped) ctx.toast(`${skipped} file${skipped > 1 ? 's' : ''} skipped — not ${cat().label.toLowerCase()}`, 'info');
    renderList();
  }

  async function addFiles() {
    const c = cat();
    const paths = await ctx.pickFiles(`Choose ${c.label.toLowerCase()} files`, [categoryFilters(c)]);
    if (paths?.length) addPaths(paths);
  }

  async function addFolder() {
    const folder = await ctx.pickFolder('Choose a folder to convert');
    if (!folder) return;
    try {
      const paths = await ctx.call('convert_collect_folder', { folder, category: state.category, recursive: true });
      if (!paths.length) {
        ctx.toast(`No ${cat().label.toLowerCase()} files in that folder`, 'info');
        return;
      }
      addPaths(paths);
    } catch (err) {
      /* toast already shown */
    }
  }

  function setCategory(id) {
    state.category = id;
    $$('#catSeg button', root).forEach((b) => b.classList.toggle('active', b.dataset.cat === id));
    state.files = [];
    state.results = [];
    renderDrop();
    refreshTargets();
    renderList();
  }

  $$('#catSeg button', root).forEach((b) => b.addEventListener('click', () => setCategory(b.dataset.cat)));
  $$('#qualitySeg button', root).forEach((b) =>
    b.addEventListener('click', () => {
      state.quality = b.dataset.q;
      $$('#qualitySeg button', root).forEach((x) => x.classList.toggle('active', x === b));
      $('#qualityNote', root).textContent = state.quality === 'high' ? 'best quality' : state.quality === 'small' ? 'smallest files' : 'good balance';
    })
  );
  targetSel.addEventListener('change', () => (state.target = targetSel.value));
  $('#overwrite', root).addEventListener('change', (e) => (state.overwrite = e.target.checked));
  $('.pick-out', root).addEventListener('click', async () => {
    const folder = await ctx.pickFolder('Choose an output folder');
    if (folder) {
      outInput.value = folder;
      state.outDir = folder;
    }
  });
  outInput.addEventListener('input', () => (state.outDir = outInput.value.trim()));
  $('#addFiles', root).addEventListener('click', addFiles);
  $('#addFolder', root).addEventListener('click', addFolder);
  $('#clearFiles', root).addEventListener('click', () => {
    state.files = [];
    state.results = [];
    renderList();
  });
  runBtn.addEventListener('click', () =>
    ctx.busy(runBtn, async () => {
      const files = validFiles();
      const jobId = uid('convert');
      ctx.startJob(jobId, `Converting ${files.length} file${files.length > 1 ? 's' : ''} to ${targetLabel(state.target)}`);
      try {
        const results = await ctx.call('convert_batch', {
          jobId, files, target: state.target, quality: state.quality, outDir: state.outDir, overwrite: state.overwrite,
        });
        state.results = results;
        renderList();
        const ok = results.filter((r) => r.ok).length;
        const bad = results.length - ok;
        $('#resultCard', root).hidden = false;
        const log = $('#resultLog', root);
        log.innerHTML = results
          .map((r) => r.ok
            ? `<span class="ok">✓</span> ${esc(basename(r.src))} → ${esc(basename(r.dst))}  <span class="dim">${esc(dirOf(r.dst))}</span>`
            : `<span class="err">✗</span> ${esc(basename(r.src))}  ${esc(r.error || 'failed')}`)
          .join('\n');
        const openBtn = $('#openOut', root);
        const firstOk = results.find((r) => r.ok);
        openBtn.hidden = !firstOk;
        openBtn.onclick = () => firstOk && ctx.openPath(state.outDir || dirOf(firstOk.dst));
        ctx.toast(`${ok} converted${bad ? `, ${bad} failed` : ''}`, bad ? 'info' : 'ok');
      } catch (err) {
        $('#resultCard', root).hidden = false;
        $('#resultLog', root).textContent = String(err?.message || err);
      } finally {
        ctx.endJob(jobId);
      }
    })
  );

  renderDrop();
  refreshTargets();
  renderList();
  runHint.textContent = 'Pick files to get started. Images are converted natively; audio, video and GIFs use ffmpeg.';
  rememberTool('convert');
}

// =====================================================================
// YouTube → MP4 / MP3
// =====================================================================
export async function youtube(root, ctx) {
  const state = { mode: 'mp4', quality: 'best', outDir: '', info: null, result: '' };

  root.innerHTML = `
    <div class="page">
      <div class="card">
        <div class="card-title"><span class="num">1</span> Paste a video link</div>
        <div class="row" style="flex-wrap:nowrap">
          <input type="url" id="url" class="grow mono" placeholder="https://www.youtube.com/watch?v=…" spellcheck="false" autocomplete="off" />
          <button class="btn" id="fetchBtn" type="button">Fetch info</button>
        </div>
        <div id="infoBox" hidden></div>
      </div>

      <div class="grid-2">
        <div class="card">
          <div class="card-title"><span class="num">2</span> What do you want?</div>
          <div class="field">
            <div class="field-label">Format</div>
            <div class="seg" id="modeSeg">
              <button type="button" data-mode="mp4" class="active">MP4 video</button>
              <button type="button" data-mode="mp3">MP3 audio</button>
            </div>
          </div>
          <div class="field">
            <label for="quality">Quality</label>
            <select id="quality"></select>
          </div>
          <div class="field">
            <label>Save to</label>
            <div class="row" style="flex-wrap:nowrap">
              <input type="text" id="outDir" class="grow" placeholder="Choose a folder…" readonly />
              <button class="btn small" id="pickDir" type="button">Choose…</button>
            </div>
          </div>
          <button class="btn primary" id="dlBtn" type="button" disabled>Download</button>
          <p class="hint">Uses <span class="mono">yt-dlp</span> and <span class="mono">ffmpeg</span> on your machine. Only download videos you have the right to save.</p>
        </div>

        <div class="card">
          <div class="card-title"><span class="num">3</span> Result</div>
          <div id="resultBox" class="result-box"><span class="hint">Your downloaded file will appear here.</span></div>
          <div class="row" id="resultActions" hidden>
            <button class="btn small" id="openFolder" type="button">Open folder</button>
            <button class="btn small ghost" id="openFile" type="button">Open file</button>
          </div>
        </div>
      </div>
    </div>`;

  const urlInput = $('#url', root);
  const fetchBtn = $('#fetchBtn', root);
  const infoBox = $('#infoBox', root);
  const qualitySel = $('#quality', root);
  const dlBtn = $('#dlBtn', root);
  const outInput = $('#outDir', root);

  const QUALITIES = {
    mp4: [['best', 'Best available'], ['1080', '1080p'], ['720', '720p'], ['480', '480p'], ['360', '360p']],
    mp3: [['best', 'Best (VBR ~245 kbps)'], ['320', '320 kbps'], ['192', '192 kbps'], ['128', '128 kbps']],
  };

  function refreshQuality() {
    qualitySel.innerHTML = QUALITIES[state.mode].map(([v, l]) => `<option value="${v}">${l}</option>`).join('');
    state.quality = QUALITIES[state.mode][0][0];
    qualitySel.value = state.quality;
  }

  function refreshDl() {
    dlBtn.disabled = !(state.info && state.outDir);
  }

  $$('#modeSeg button', root).forEach((b) =>
    b.addEventListener('click', () => {
      state.mode = b.dataset.mode;
      $$('#modeSeg button', root).forEach((x) => x.classList.toggle('active', x === b));
      refreshQuality();
    })
  );
  qualitySel.addEventListener('change', () => (state.quality = qualitySel.value));

  $('#pickDir', root).addEventListener('click', async () => {
    const folder = await ctx.pickFolder('Choose where to save downloads');
    if (folder) {
      state.outDir = folder;
      outInput.value = folder;
      refreshDl();
    }
  });

  $('#url', root).addEventListener('keydown', (e) => {
    if (e.key === 'Enter') fetchBtn.click();
  });

  fetchBtn.addEventListener('click', () =>
    ctx.busy(fetchBtn, async () => {
      const url = urlInput.value.trim();
      if (!url) {
        ctx.toast('Paste a video link first', 'info');
        return;
      }
      try {
        const info = await ctx.call('youtube_info', { url });
        state.info = info;
        infoBox.hidden = false;
        const thumb = info.thumbnail
          ? `<img src="${esc(info.thumbnail)}" alt="" style="width:168px;aspect-ratio:16/9;object-fit:cover;border-radius:10px;border:1px solid var(--line-soft);flex:none" onerror="this.style.display='none'" />`
          : '';
        infoBox.innerHTML = `
          <div class="row" style="align-items:flex-start;flex-wrap:nowrap;gap:14px;margin-top:4px">
            ${thumb}
            <div class="stack" style="gap:4px;min-width:0">
              <strong style="font-size:14.5px;line-height:1.35">${esc(info.title || 'Untitled')}</strong>
              <span class="hint">${esc(info.uploader || '')}${info.duration ? ` · ${esc(fmtDuration(info.duration))}` : ''}${info.view_count ? ` · ${Number(info.view_count).toLocaleString()} views` : ''}</span>
              ${info.webpage_url ? `<span class="hint mono" style="word-break:break-all">${esc(info.webpage_url)}</span>` : ''}
            </div>
          </div>`;
        refreshDl();
      } catch (err) {
        state.info = null;
        refreshDl();
      }
    })
  );

  dlBtn.addEventListener('click', () =>
    ctx.busy(dlBtn, async () => {
      const url = urlInput.value.trim();
      const jobId = uid('yt');
      ctx.startJob(jobId, `${state.mode === 'mp3' ? 'Extracting audio' : 'Downloading video'}…`);
      try {
        const path = await ctx.call('youtube_download', {
          jobId, url, mode: state.mode, quality: state.quality, outDir: state.outDir,
        });
        state.result = path;
        $('#resultBox', root).innerHTML = `<div class="row spread"><span class="mono" style="word-break:break-all">${esc(path)}</span></div>`;
        $('#resultActions', root).hidden = false;
        ctx.toast('Download complete', 'ok');
      } catch (err) {
        $('#resultBox', root).innerHTML = `<span class="hint err">${esc(err?.message || err)}</span>`;
      } finally {
        ctx.endJob(jobId);
      }
    })
  );

  $('#openFolder', root).addEventListener('click', () => state.result && ctx.openPath(dirOf(state.result)));
  $('#openFile', root).addEventListener('click', () => state.result && ctx.openPath(state.result));
  refreshQuality();
  rememberTool('youtube');
}

// =====================================================================
// GIF Maker
// =====================================================================
export async function gif(root, ctx) {
  const state = { tab: 'images', images: [], video: '', outPath: '' };

  root.innerHTML = `
    <div class="page">
      <div class="card">
        <div class="card-head">
          <div class="card-title"><span class="num">1</span> Source</div>
          <div class="seg" id="gifTabs">
            <button type="button" data-tab="images" class="active">From images</button>
            <button type="button" data-tab="video">From video</button>
          </div>
        </div>
        <div id="imagePane">
          <div id="gifDrop"></div>
          <div class="row">
            <button class="btn small" id="addImgs" type="button">Add images</button>
            <button class="btn small ghost" id="clearImgs" type="button">Clear</button>
            <span class="hint grow" style="text-align:right">They play in the order shown.</span>
          </div>
          <div class="file-list" id="gifList"></div>
        </div>
        <div id="videoPane" hidden>
          <div class="row" style="flex-wrap:nowrap">
            <input type="text" id="videoPath" class="grow" placeholder="Choose a video file…" readonly />
            <button class="btn small" id="pickVideo" type="button">Choose video…</button>
          </div>
        </div>
      </div>

      <div class="grid-2">
        <div class="card">
          <div class="card-title"><span class="num">2</span> GIF settings</div>
          <div class="slider-row">
            <div class="top"><span>Width</span><b id="widthVal">480 px</b></div>
            <input type="range" id="gifWidth" min="80" max="1280" step="10" value="480" />
          </div>
          <div class="slider-row">
            <div class="top"><span>Frame rate</span><b id="fpsVal">10 fps</b></div>
            <input type="range" id="gifFps" min="1" max="30" step="1" value="10" />
          </div>
          <label class="check"><input type="checkbox" id="loopForever" checked /> Loop forever</label>
          <div class="field">
            <label>Output file</label>
            <div class="row" style="flex-wrap:nowrap">
              <input type="text" id="gifOut" class="grow" placeholder="Choose where to save the GIF…" readonly />
              <button class="btn small" id="pickGifOut" type="button">Save as…</button>
            </div>
          </div>
          <button class="btn primary" id="makeGif" type="button" disabled>Make GIF</button>
          <p class="hint">ffmpeg builds an optimised colour palette so the GIF stays crisp and small.</p>
        </div>
        <div class="card">
          <div class="card-title"><span class="num">3</span> Result</div>
          <div id="gifResult" class="result-box"><span class="hint">Your GIF will appear here.</span></div>
          <div class="row" id="gifActions" hidden>
            <button class="btn small" id="openGifFolder" type="button">Open folder</button>
          </div>
        </div>
      </div>
    </div>`;

  const listEl = $('#gifList', root);
  const makeBtn = $('#makeGif', root);
  const widthInput = $('#gifWidth', root);
  const fpsInput = $('#gifFps', root);
  const outInput = $('#gifOut', root);

  function renderDrop() {
    const host = $('#gifDrop', root);
    host.innerHTML = dropZone('Drop images here or click to browse', 'PNG, JPG, WebP, BMP, TIFF or GIF — each image becomes a frame', 'gifDropZone');
    $('#gifDropZone', host).addEventListener('click', addImages);
    ctx.onDrop((paths) => {
      if (state.tab === 'video') {
        const v = paths.find((p) => FILTERS.video.slice(1).includes(extOf(p)));
        if (v) setVideo(v);
      } else {
        const imgs = paths.filter((p) => FILTERS.images.slice(1).includes(extOf(p)));
        if (imgs.length) {
          state.images.push(...imgs.filter((p) => !state.images.includes(p)));
          renderImages();
        }
      }
    });
  }

  async function addImages() {
    const paths = await ctx.pickFiles('Choose images', [FILTERS.images]);
    if (paths?.length) {
      state.images.push(...paths.filter((p) => !state.images.includes(p)));
      renderImages();
    }
  }

  function renderImages() {
    renderFileList(listEl, state.images, {
      onRemove: (i) => {
        state.images.splice(i, 1);
        renderImages();
      },
      empty: 'No images yet — add a few frames.',
      showMeta: (p, i) => `frame ${state.images.indexOf(p) + 1}`,
    });
    if (!state.images.length) listEl.innerHTML = '<p class="hint">No images yet — add a few frames.</p>';
    refresh();
  }

  function setVideo(path) {
    state.video = path;
    $('#videoPath', root).value = path;
    refresh();
  }

  function refresh() {
    makeBtn.disabled = !state.outPath || (state.tab === 'images' ? state.images.length < 1 : !state.video);
  }

  $$('#gifTabs button', root).forEach((b) =>
    b.addEventListener('click', () => {
      state.tab = b.dataset.tab;
      $$('#gifTabs button', root).forEach((x) => x.classList.toggle('active', x === b));
      $('#imagePane', root).hidden = state.tab !== 'images';
      $('#videoPane', root).hidden = state.tab !== 'video';
      refresh();
    })
  );

  $('#addImgs', root).addEventListener('click', addImages);
  $('#clearImgs', root).addEventListener('click', () => {
    state.images = [];
    renderImages();
  });
  $('#pickVideo', root).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Choose a video', [FILTERS.video], false);
    if (paths?.[0]) setVideo(paths[0]);
  });
  widthInput.addEventListener('input', () => ($('#widthVal', root).textContent = `${widthInput.value} px`));
  fpsInput.addEventListener('input', () => ($('#fpsVal', root).textContent = `${fpsInput.value} fps`));
  $('#pickGifOut', root).addEventListener('click', async () => {
    const p = await ctx.pickSave('Save GIF as', 'animation.gif', [['GIF', 'gif']]);
    if (p) {
      state.outPath = p.toLowerCase().endsWith('.gif') ? p : p + '.gif';
      outInput.value = state.outPath;
      refresh();
    }
  });

  makeBtn.addEventListener('click', () =>
    ctx.busy(makeBtn, async () => {
      const jobId = uid('gif');
      ctx.startJob(jobId, 'Making GIF…');
      try {
        const args = {
          jobId, outPath: state.outPath, width: Number(widthInput.value), fps: Number(fpsInput.value), loopForever: $('#loopForever', root).checked,
        };
        const path = state.tab === 'images'
          ? await ctx.call('gif_images', { ...args, images: state.images })
          : await ctx.call('gif_video', { ...args, video: state.video });
        $('#gifResult', root).innerHTML = `<span class="mono" style="word-break:break-all">${esc(path)}</span>`;
        $('#gifActions', root).hidden = false;
        ctx.toast('GIF created', 'ok');
      } catch (err) {
        $('#gifResult', root).innerHTML = `<span class="hint err">${esc(err?.message || err)}</span>`;
      } finally {
        ctx.endJob(jobId);
      }
    })
  );
  $('#openGifFolder', root).addEventListener('click', () => state.outPath && ctx.openPath(dirOf(state.outPath)));

  renderDrop();
  renderImages();
  wireRanges(root);
  rememberTool('gif');
}

// =====================================================================
// Voice Changer
// =====================================================================
export async function voice(root, ctx) {
  const presetsRaw = await ctx.call('voice_presets');
  const presets = (presetsRaw || []).map((p) => (Array.isArray(p) ? { name: p[0], settings: p[1] } : p));
  const state = { src: '', dst: '', settings: { pitch: 0, echo: 0, robot: 0, robot_freq: 50 }, format: 'mp3' };

  root.innerHTML = `
    <div class="page">
      <div class="grid-2 wide-left">
        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">1</span> Input audio or video</div>
            <div id="voiceDrop"></div>
            <div class="row" style="flex-wrap:nowrap">
              <input type="text" id="voiceSrc" class="grow" placeholder="No file chosen" readonly />
              <button class="btn small" id="pickVoiceSrc" type="button">Choose file…</button>
            </div>
          </div>
          <div class="card">
            <div class="card-title"><span class="num">2</span> Effect</div>
            <div class="row" id="presetRow">
              ${presets.map((p) => `<button class="btn small" type="button" data-preset="${esc(p.name)}">${esc(p.name)}</button>`).join('')}
              <button class="btn small ghost" type="button" id="neutral">Neutral</button>
            </div>
            <div class="grid-2">
              <div class="slider-row">
                <div class="top"><span>Pitch</span><b id="pitchVal">0 st</b></div>
                <input type="range" id="pitch" min="-12" max="12" step="1" value="0" />
              </div>
              <div class="slider-row">
                <div class="top"><span>Echo</span><b id="echoVal">0%</b></div>
                <input type="range" id="echo" min="0" max="1" step="0.05" value="0" />
              </div>
              <div class="slider-row">
                <div class="top"><span>Robot buzz</span><b id="robotVal">0%</b></div>
                <input type="range" id="robot" min="0" max="1" step="0.05" value="0" />
              </div>
              <div class="slider-row">
                <div class="top"><span>Buzz frequency</span><b id="freqVal">50 Hz</b></div>
                <input type="range" id="freq" min="10" max="200" step="1" value="50" />
              </div>
            </div>
            <p class="hint">Pitch shifting uses ffmpeg's rubberband filter; if your ffmpeg build lacks it, pitch changes will report an error while echo and robot still work.</p>
          </div>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">3</span> Save as</div>
            <div class="field">
              <label for="voiceFmt">Format</label>
              <select id="voiceFmt">
                <option value="mp3">MP3 audio</option>
                <option value="wav">WAV audio</option>
                <option value="ogg">OGG audio</option>
                <option value="flac">FLAC audio</option>
                <option value="m4a">M4A audio</option>
              </select>
            </div>
            <div class="field">
              <label>Output file</label>
              <div class="row" style="flex-wrap:nowrap">
                <input type="text" id="voiceDst" class="grow" placeholder="Choose where to save…" readonly />
                <button class="btn small" id="pickVoiceDst" type="button">Save as…</button>
              </div>
            </div>
            <button class="btn primary" id="voiceRun" type="button" disabled>Apply effect</button>
            <div id="voiceResult" class="result-box"><span class="hint">The processed file will appear here.</span></div>
            <div class="row" id="voiceActions" hidden><button class="btn small" id="openVoiceOut" type="button">Open folder</button></div>
          </div>
        </div>
      </div>
    </div>`;

  const sliders = {
    pitch: $('#pitch', root), echo: $('#echo', root), robot: $('#robot', root), freq: $('#freq', root),
  };
  const runBtn = $('#voiceRun', root);
  const fmtSel = $('#voiceFmt', root);

  function refreshLabels() {
    $('#pitchVal', root).textContent = `${state.settings.pitch > 0 ? '+' : ''}${state.settings.pitch} st`;
    $('#echoVal', root).textContent = `${Math.round(state.settings.echo * 100)}%`;
    $('#robotVal', root).textContent = `${Math.round(state.settings.robot * 100)}%`;
    $('#freqVal', root).textContent = `${Math.round(state.settings.robot_freq)} Hz`;
    runBtn.disabled = !state.src || !state.dst;
  }

  function applySettings(s) {
    state.settings = { pitch: 0, echo: 0, robot: 0, robot_freq: 50, ...s };
    sliders.pitch.value = state.settings.pitch;
    sliders.echo.value = state.settings.echo;
    sliders.robot.value = state.settings.robot;
    sliders.freq.value = state.settings.robot_freq;
    wireRanges(root);
    refreshLabels();
  }

  Object.entries(sliders).forEach(([key, input]) => {
    input.addEventListener('input', () => {
      const map = { pitch: 'pitch', echo: 'echo', robot: 'robot', freq: 'robot_freq' };
      state.settings[map[key]] = Number(input.value);
      refreshLabels();
    });
  });

  $('#presetRow', root).querySelectorAll('[data-preset]').forEach((b) =>
    b.addEventListener('click', () => {
      const p = presets.find((x) => x.name === b.dataset.preset);
      if (p) applySettings(p.settings);
    })
  );
  $('#neutral', root).addEventListener('click', () => applySettings({}));

  function setSrc(path) {
    state.src = path;
    $('#voiceSrc', root).value = path;
    const auto = joinPath(dirOf(path), `${stem(path)}-voice.${state.format}`);
    state.dst = auto;
    $('#voiceDst', root).value = auto;
    refreshLabels();
  }

  const host = $('#voiceDrop', root);
  host.innerHTML = dropZone('Drop an audio or video file here', 'MP3, WAV, FLAC, OGG, M4A, MP4, WebM, MKV, MOV…', 'voiceDropZone');
  $('#voiceDropZone', host).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Choose audio or video', [FILTERS.media], false);
    if (paths?.[0]) setSrc(paths[0]);
  });
  ctx.onDrop((paths) => {
    const p = paths.find((x) => FILTERS.media.slice(1).includes(extOf(x)));
    if (p) setSrc(p);
  });

  fmtSel.addEventListener('change', () => {
    state.format = fmtSel.value;
    if (state.src) {
      state.dst = joinPath(dirOf(state.src), `${stem(state.src)}-voice.${state.format}`);
      $('#voiceDst', root).value = state.dst;
    }
    refreshLabels();
  });

  $('#pickVoiceDst', root).addEventListener('click', async () => {
    const p = await ctx.pickSave('Save voice as', state.src ? `${stem(state.src)}-voice.${state.format}` : `voice.${state.format}`, [[state.format.toUpperCase(), state.format]]);
    if (p) {
      state.dst = extOf(p) === state.format ? p : `${p}.${state.format}`;
      $('#voiceDst', root).value = state.dst;
      refreshLabels();
    }
  });

  runBtn.addEventListener('click', () =>
    ctx.busy(runBtn, async () => {
      const jobId = uid('voice');
      ctx.startJob(jobId, 'Applying voice effect…');
      try {
        const path = await ctx.call('voice_convert', { jobId, src: state.src, dst: state.dst, settings: state.settings });
        $('#voiceResult', root).innerHTML = `<span class="mono" style="word-break:break-all">${esc(path)}</span>`;
        $('#voiceActions', root).hidden = false;
        ctx.toast('Voice effect applied', 'ok');
      } catch (err) {
        $('#voiceResult', root).innerHTML = `<span class="hint err">${esc(err?.message || err)}</span>`;
      } finally {
        ctx.endJob(jobId);
      }
    })
  );
  $('#openVoiceOut', root).addEventListener('click', () => state.dst && ctx.openPath(dirOf(state.dst)));

  applySettings({});
  wireRanges(root);
  rememberTool('voice');
}

// =====================================================================
// Audio Clean-up
// =====================================================================
export async function audioclean(root, ctx) {
  const targetsRaw = await ctx.call('audioclean_targets');
  const targets = (targetsRaw || []).map((t) => (Array.isArray(t) ? { lufs: t[0], label: t[1] } : t));
  const state = {
    src: '', dst: '', format: 'mp3',
    settings: { normalise: true, target_lufs: -14, denoise: true, strength: 'medium' },
  };

  root.innerHTML = `
    <div class="page">
      <div class="grid-2 wide-left">
        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">1</span> Input audio or video</div>
            <div id="cleanDrop"></div>
            <div class="row" style="flex-wrap:nowrap">
              <input type="text" id="cleanSrc" class="grow" placeholder="No file chosen" readonly />
              <button class="btn small" id="pickCleanSrc" type="button">Choose file…</button>
            </div>
          </div>
          <div class="card">
            <div class="card-title"><span class="num">2</span> Clean-up steps</div>
            <label class="check"><input type="checkbox" id="cleanDenoise" checked /> Reduce background noise <span class="hint">(afftdn)</span></label>
            <div class="field">
              <label for="cleanStrength">Noise reduction strength</label>
              <select id="cleanStrength">
                <option value="light">Light</option>
                <option value="medium" selected>Medium</option>
                <option value="strong">Strong</option>
              </select>
            </div>
            <hr class="divider" />
            <label class="check"><input type="checkbox" id="cleanNorm" checked /> Normalise loudness <span class="hint">(loudnorm)</span></label>
            <div class="field">
              <label for="cleanTarget">Target loudness</label>
              <select id="cleanTarget">
                ${targets.map((t) => `<option value="${t.lufs}"${Number(t.lufs) === -14 ? ' selected' : ''}>${esc(t.label)}</option>`).join('')}
              </select>
            </div>
            <p class="hint">The input can be audio or a video — the audio track is extracted automatically.</p>
          </div>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">3</span> Save as</div>
            <div class="field">
              <label for="cleanFmt">Format</label>
              <select id="cleanFmt">
                <option value="mp3">MP3 audio</option>
                <option value="wav">WAV audio</option>
                <option value="flac">FLAC audio</option>
                <option value="ogg">OGG audio</option>
              </select>
            </div>
            <div class="field">
              <label>Output file</label>
              <div class="row" style="flex-wrap:nowrap">
                <input type="text" id="cleanDst" class="grow" placeholder="Choose where to save…" readonly />
                <button class="btn small" id="pickCleanDst" type="button">Save as…</button>
              </div>
            </div>
            <button class="btn primary" id="cleanRun" type="button" disabled>Clean audio</button>
            <div id="cleanResult" class="result-box"><span class="hint">The cleaned file will appear here.</span></div>
            <div class="row" id="cleanActions" hidden><button class="btn small" id="openCleanOut" type="button">Open folder</button></div>
          </div>
        </div>
      </div>
    </div>`;

  const runBtn = $('#cleanRun', root);
  const fmtSel = $('#cleanFmt', root);
  const denoise = $('#cleanDenoise', root);
  const norm = $('#cleanNorm', root);

  function sync() {
    state.settings.denoise = denoise.checked;
    state.settings.normalise = norm.checked;
    state.settings.strength = $('#cleanStrength', root).value;
    state.settings.target_lufs = Number($('#cleanTarget', root).value);
    $('#cleanStrength', root).disabled = !denoise.checked;
    $('#cleanTarget', root).disabled = !norm.checked;
    runBtn.disabled = !state.src || !state.dst || (!denoise.checked && !norm.checked);
  }

  function setSrc(path) {
    state.src = path;
    $('#cleanSrc', root).value = path;
    state.dst = joinPath(dirOf(path), `${stem(path)}-clean.${state.format}`);
    $('#cleanDst', root).value = state.dst;
    sync();
  }

  const host = $('#cleanDrop', root);
  host.innerHTML = dropZone('Drop an audio or video file here', 'Noise reduction and loudness normalising in one pass', 'cleanDropZone');
  $('#cleanDropZone', host).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Choose audio or video', [FILTERS.media], false);
    if (paths?.[0]) setSrc(paths[0]);
  });
  ctx.onDrop((paths) => {
    const p = paths.find((x) => FILTERS.media.slice(1).includes(extOf(x)));
    if (p) setSrc(p);
  });

  [denoise, norm, $('#cleanStrength', root), $('#cleanTarget', root)].forEach((el) => el.addEventListener('change', sync));
  fmtSel.addEventListener('change', () => {
    state.format = fmtSel.value;
    if (state.src) {
      state.dst = joinPath(dirOf(state.src), `${stem(state.src)}-clean.${state.format}`);
      $('#cleanDst', root).value = state.dst;
    }
    sync();
  });
  $('#pickCleanDst', root).addEventListener('click', async () => {
    const p = await ctx.pickSave('Save cleaned audio as', state.src ? `${stem(state.src)}-clean.${state.format}` : `clean.${state.format}`, [[state.format.toUpperCase(), state.format]]);
    if (p) {
      state.dst = extOf(p) === state.format ? p : `${p}.${state.format}`;
      $('#cleanDst', root).value = state.dst;
      sync();
    }
  });

  runBtn.addEventListener('click', () =>
    ctx.busy(runBtn, async () => {
      const jobId = uid('clean');
      ctx.startJob(jobId, 'Cleaning audio…');
      try {
        const path = await ctx.call('audioclean_run', { jobId, src: state.src, dst: state.dst, settings: state.settings });
        $('#cleanResult', root).innerHTML = `<span class="mono" style="word-break:break-all">${esc(path)}</span>`;
        $('#cleanActions', root).hidden = false;
        ctx.toast('Audio cleaned', 'ok');
      } catch (err) {
        $('#cleanResult', root).innerHTML = `<span class="hint err">${esc(err?.message || err)}</span>`;
      } finally {
        ctx.endJob(jobId);
      }
    })
  );
  $('#openCleanOut', root).addEventListener('click', () => state.dst && ctx.openPath(dirOf(state.dst)));

  sync();
  rememberTool('audioclean');
}
