// Developer & file pages: Text Tools, Unit Converter, Bulk Rename,
// Passwords & Hashes, Cryptography, Random Picker and Archive Manager.

import {
  $, $$, esc, basename, dirOf, stem, extOf, joinPath, uid, debounce, wireRanges,
  renderFileList, FILTERS, fmtBytes,
} from '../util.js';
import { ICON } from '../registry.js';
import { rememberTool } from './home.js';

function dropZone(title, hint, id) {
  return `
    <button class="drop" id="${id}" type="button">
      <span class="drop-icon">${ICON.convert}</span>
      <span><strong>${esc(title)}</strong><span>${esc(hint)}</span></span>
    </button>`;
}

// =====================================================================
// Text Tools
// =====================================================================
export async function texttools(root, ctx) {
  const opsRaw = await ctx.call('text_ops');
  const ops = (opsRaw || []).map((o) => (Array.isArray(o) ? { id: o[0], label: o[1] } : o));
  const STAT_LABELS = {
    characters: 'Characters', characters_no_spaces: 'No spaces', words: 'Words', lines: 'Lines', sentences: 'Sentences',
  };

  root.innerHTML = `
    <div class="page">
      <div class="grid-2">
        <div class="card">
          <div class="card-head">
            <div class="card-title"><span class="num">1</span> Input</div>
            <div class="row">
              <button class="btn small" id="ttLoad" type="button">Open file…</button>
              <button class="btn small ghost" id="ttClear" type="button">Clear</button>
            </div>
          </div>
          <textarea id="ttIn" rows="11" placeholder="Type or paste text here…" spellcheck="false"></textarea>
          <div class="row" id="ttStats" style="gap:6px"></div>
        </div>

        <div class="card">
          <div class="card-title"><span class="num">2</span> Operations</div>
          <div class="field">
            <label for="ttOp">Transform</label>
            <div class="row" style="flex-wrap:nowrap">
              <select id="ttOp" class="grow">${ops.map((o) => `<option value="${esc(o.id)}">${esc(o.label)}</option>`).join('')}</select>
              <button class="btn" id="ttApply" type="button">Apply</button>
            </div>
          </div>
          <hr class="divider" />
          <div class="field">
            <label>Find &amp; replace</label>
            <div class="row">
              <input type="text" id="ttFind" class="grow" placeholder="Find…" spellcheck="false" />
              <input type="text" id="ttRepl" class="grow" placeholder="Replace with…" spellcheck="false" />
            </div>
            <div class="row">
              <label class="check"><input type="checkbox" id="ttCase" /> Case sensitive</label>
              <label class="check"><input type="checkbox" id="ttWord" /> Whole words only</label>
              <button class="btn small" id="ttReplace" type="button">Replace</button>
            </div>
          </div>
          <hr class="divider" />
          <div class="card-head">
            <div class="card-title"><span class="num">3</span> Output</div>
            <div class="row">
              <button class="btn small ghost" id="ttUse" type="button">Use as input</button>
              <button class="btn small" id="ttSave" type="button">Save to file…</button>
              <button class="btn small" id="ttCopy" type="button">Copy</button>
            </div>
          </div>
          <textarea id="ttOut" rows="8" placeholder="The result will appear here (you can edit it too)…" spellcheck="false"></textarea>
          <p class="hint" id="ttInfo"></p>
        </div>
      </div>
    </div>`;

  const input = $('#ttIn', root);
  const output = $('#ttOut', root);
  const statsHost = $('#ttStats', root);
  const info = $('#ttInfo', root);

  const refreshStats = debounce(async () => {
    const text = input.value;
    try {
      const c = await ctx.invoke('text_count', { text });
      statsHost.innerHTML = Object.entries(STAT_LABELS)
        .map(([key, label]) => `<span class="badge" title="${esc(label)}">${esc(label)}: <b class="mono" style="color:var(--text)">${Number(c?.[key] ?? 0).toLocaleString()}</b></span>`)
        .join('');
    } catch {
      statsHost.innerHTML = '';
    }
  }, 110);

  input.addEventListener('input', refreshStats);

  $('#ttLoad', root).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Open a text file', [['Text & data', 'txt', 'md', 'markdown', 'json', 'csv', 'tsv', 'yaml', 'yml', 'html', 'htm', 'log', 'xml'], ['All files', '*']], false);
    if (!paths?.[0]) return;
    try {
      input.value = await ctx.call('read_text_file', { path: paths[0] });
      info.textContent = `Loaded ${basename(paths[0])}`;
      refreshStats();
    } catch {
      /* toast shown */
    }
  });

  $('#ttClear', root).addEventListener('click', () => {
    input.value = '';
    output.value = '';
    info.textContent = '';
    refreshStats();
  });

  $('#ttApply', root).addEventListener('click', () =>
    ctx.busy($('#ttApply', root), async () => {
      const op = $('#ttOp', root).value;
      try {
        output.value = await ctx.call('text_transform', { text: input.value, op });
        const label = ops.find((o) => o.id === op)?.label || op;
        info.textContent = `Applied “${label}”.`;
      } catch {
        /* toast shown */
      }
    })
  );

  $('#ttReplace', root).addEventListener('click', () =>
    ctx.busy($('#ttReplace', root), async () => {
      try {
        output.value = await ctx.call('text_replace', {
          text: input.value, find: $('#ttFind', root).value, replace: $('#ttRepl', root).value,
          caseSensitive: $('#ttCase', root).checked, wholeWord: $('#ttWord', root).checked,
        });
        info.textContent = 'Replacement applied to the input.';
      } catch {
        /* toast shown */
      }
    })
  );

  $('#ttUse', root).addEventListener('click', () => {
    input.value = output.value;
    refreshStats();
  });
  $('#ttCopy', root).addEventListener('click', () => ctx.copy(output.value));
  $('#ttSave', root).addEventListener('click', async () => {
    const out = await ctx.pickSave('Save output as', 'output.txt', [['Text file', 'txt'], ['Markdown', 'md'], ['All files', '*']]);
    if (!out) return;
    try {
      await ctx.call('write_text_file', { path: out, content: output.value });
      ctx.toast('Saved', 'ok');
    } catch {
      /* toast shown */
    }
  });

  refreshStats();
  rememberTool('texttools');
}

// =====================================================================
// Unit Converter
// =====================================================================
export async function units(root, ctx) {
  const catsRaw = await ctx.call('units_categories');
  const cats = (catsRaw || []).map((c) => (Array.isArray(c) ? { id: c[0], label: c[1], units: c[2] } : c));
  const first = cats[0];

  root.innerHTML = `
    <div class="page">
      <div class="grid-2">
        <div class="card">
          <div class="card-title"><span class="num">1</span> Convert</div>
          <div class="field">
            <label for="uCat">Category</label>
            <select id="uCat">${cats.map((c) => `<option value="${esc(c.id)}">${esc(c.label)}</option>`).join('')}</select>
          </div>
          <div class="field">
            <label for="uValue">Value</label>
            <input type="text" id="uValue" class="mono" inputmode="decimal" value="1" autocomplete="off" spellcheck="false" />
          </div>
          <div class="grid-2">
            <div class="field">
              <label for="uFrom">From</label>
              <select id="uFrom"></select>
            </div>
            <div class="field">
              <label for="uTo">To</label>
              <select id="uTo"></select>
            </div>
          </div>
          <button class="btn small" id="uSwap" type="button" style="align-self:flex-start">⇅ Swap units</button>
        </div>

        <div class="card">
          <div class="card-title"><span class="num">2</span> Result</div>
          <div class="result-box big" id="uResult">—</div>
          <p class="hint" id="uFormula"></p>
          <div class="row">
            <button class="btn small" id="uCopy" type="button">Copy result</button>
          </div>
          <p class="hint">Type in the value box and the result updates as you type.</p>
        </div>
      </div>
    </div>`;

  const catSel = $('#uCat', root), fromSel = $('#uFrom', root), toSel = $('#uTo', root), valueInput = $('#uValue', root);
  const resultEl = $('#uResult', root), formulaEl = $('#uFormula', root);
  let current = first;

  function labelOf(cat, id) {
    const u = cat.units.find((x) => x.id === id);
    return u ? `${u.label}${u.short && u.short !== u.label ? ` (${u.short})` : ''}` : id;
  }

  function fillUnits(cat) {
    current = cat;
    const html = cat.units.map((u) => `<option value="${esc(u.id)}">${esc(labelOf(cat, u.id))}</option>`).join('');
    fromSel.innerHTML = html;
    toSel.innerHTML = html;
    fromSel.value = cat.units[0]?.id || '';
    toSel.value = cat.units[1]?.id || cat.units[0]?.id || '';
    convert();
  }

  const convert = debounce(async () => {
    const raw = valueInput.value.trim();
    const value = Number(raw);
    if (raw === '' || Number.isNaN(value)) {
      resultEl.textContent = '—';
      formulaEl.textContent = 'Enter a number to convert.';
      return;
    }
    try {
      const res = await ctx.call('unit_convert', { category: current.id, from: fromSel.value, to: toSel.value, value });
      const formatted = await ctx.invoke('unit_format', { value: res });
      resultEl.textContent = formatted;
      formulaEl.textContent = `${raw} ${labelOf(current, fromSel.value)} = ${formatted} ${labelOf(current, toSel.value)}`;
    } catch (err) {
      resultEl.textContent = '—';
      formulaEl.textContent = typeof err === 'string' ? err : err?.message || String(err);
    }
  }, 70);

  catSel.addEventListener('change', () => {
    const cat = cats.find((c) => c.id === catSel.value);
    if (cat) fillUnits(cat);
  });
  fromSel.addEventListener('change', convert);
  toSel.addEventListener('change', convert);
  valueInput.addEventListener('input', convert);
  valueInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') convert();
  });
  $('#uSwap', root).addEventListener('click', () => {
    const tmp = fromSel.value;
    fromSel.value = toSel.value;
    toSel.value = tmp;
    convert();
  });
  $('#uCopy', root).addEventListener('click', () => {
    if (resultEl.textContent && resultEl.textContent !== '—') ctx.copy(resultEl.textContent);
  });

  if (first) fillUnits(first);
  rememberTool('units');
}

// =====================================================================
// Bulk Rename
// =====================================================================
export async function rename(root, ctx) {
  const state = { folder: '', rows: [], busy: false };
  const DEFAULTS = {
    find: '', replace: '', case_sensitive: true, prefix: '', suffix: '', numbering: false,
    number_start: 1, number_step: 1, number_pad: 3, number_sep: '_', number_position: 'end',
  };

  root.innerHTML = `
    <div class="page">
      <div class="card">
        <div class="card-title"><span class="num">1</span> Folder</div>
        <div class="row" style="flex-wrap:nowrap">
          <input type="text" id="rnFolder" class="grow" placeholder="Choose the folder whose files you want to rename…" readonly />
          <button class="btn small" id="rnPick" type="button">Choose folder…</button>
        </div>
      </div>

      <div class="grid-2">
        <div class="card">
          <div class="card-title"><span class="num">2</span> Rename rules</div>
          <div class="field">
            <label>Find &amp; replace</label>
            <div class="row">
              <input type="text" id="rnFind" class="grow" placeholder="Find text…" spellcheck="false" />
              <input type="text" id="rnRepl" class="grow" placeholder="Replace with…" spellcheck="false" />
            </div>
          </div>
          <label class="check"><input type="checkbox" id="rnCase" checked /> Case sensitive find</label>
          <div class="grid-2">
            <div class="field">
              <label for="rnPrefix">Prefix</label>
              <input type="text" id="rnPrefix" placeholder="e.g. holiday_" spellcheck="false" />
            </div>
            <div class="field">
              <label for="rnSuffix">Suffix</label>
              <input type="text" id="rnSuffix" placeholder="e.g. _final" spellcheck="false" />
            </div>
          </div>
          <hr class="divider" />
          <label class="check"><input type="checkbox" id="rnNumbering" /> Add auto-numbering</label>
          <div class="grid-3" id="rnNumBox">
            <div class="field">
              <label for="rnStart">Start at</label>
              <input type="number" id="rnStart" value="1" step="1" />
            </div>
            <div class="field">
              <label for="rnStep">Step</label>
              <input type="number" id="rnStep" value="1" step="1" />
            </div>
            <div class="field">
              <label for="rnPad">Padding</label>
              <input type="number" id="rnPad" value="3" min="1" max="12" step="1" />
            </div>
          </div>
          <div class="grid-2">
            <div class="field">
              <label for="rnSep">Separator</label>
              <input type="text" id="rnSep" value="_" style="width:90px" spellcheck="false" />
            </div>
            <div class="field">
              <label for="rnPos">Number position</label>
              <select id="rnPos">
                <option value="end">At the end</option>
                <option value="start">At the start</option>
              </select>
            </div>
          </div>
          <p class="hint">Nothing changes until you press Rename — the preview below is just a plan.</p>
        </div>

        <div class="card">
          <div class="card-head">
            <div class="card-title"><span class="num">3</span> Preview</div>
            <span class="badge" id="rnBadge">No folder</span>
          </div>
          <div class="file-list" id="rnList" style="max-height:380px"><p class="hint">Choose a folder to see the planned renames.</p></div>
          <button class="btn primary" id="rnApply" type="button" disabled>Rename files</button>
          <div id="rnResult" class="result-box" hidden></div>
        </div>
      </div>
    </div>`;

  const folderInput = $('#rnFolder', root);
  const listEl = $('#rnList', root);
  const badge = $('#rnBadge', root);
  const applyBtn = $('#rnApply', root);

  const options = () => ({
    find: $('#rnFind', root).value,
    replace: $('#rnRepl', root).value,
    case_sensitive: $('#rnCase', root).checked,
    prefix: $('#rnPrefix', root).value,
    suffix: $('#rnSuffix', root).value,
    numbering: $('#rnNumbering', root).checked,
    number_start: Number($('#rnStart', root).value) || 0,
    number_step: Number($('#rnStep', root).value) || 0,
    number_pad: Math.max(1, Number($('#rnPad', root).value) || 1),
    number_sep: $('#rnSep', root).value,
    number_position: $('#rnPos', root).value,
  });

  function renderPlan() {
    const rows = state.rows;
    if (!state.folder) {
      listEl.innerHTML = '<p class="hint">Choose a folder to see the planned renames.</p>';
      badge.className = 'badge';
      badge.textContent = 'No folder';
      applyBtn.disabled = true;
      applyBtn.textContent = 'Rename files';
      return;
    }
    if (!rows.length) {
      listEl.innerHTML = '<p class="hint">This folder has no files to rename.</p>';
      badge.className = 'badge';
      badge.textContent = 'Empty folder';
      applyBtn.disabled = true;
      applyBtn.textContent = 'Rename files';
      return;
    }
    const changed = rows.filter((r) => r.old !== r.new);
    const problems = rows.filter((r) => r.status !== 'ok');
    listEl.innerHTML = '';
    for (const r of rows) {
      const row = document.createElement('div');
      const isChanged = r.old !== r.new;
      const bad = r.status !== 'ok';
      row.className = `file-item${bad ? ' err' : isChanged ? ' ok' : ''}`;
      row.innerHTML = `<span class="fname" title="${esc(r.old)} → ${esc(r.new)}">${esc(r.old)} <span style="color:var(--faint)">→</span> <b style="font-weight:600;color:${bad ? 'var(--rose)' : isChanged ? 'var(--text)' : 'var(--faint)'}">${esc(r.new)}</b></span>
        <span class="fmeta">${bad ? esc(r.reason || r.status) : isChanged ? 'will rename' : 'unchanged'}</span>`;
      listEl.appendChild(row);
    }
    badge.className = `badge${problems.length ? ' err' : changed.length ? ' warn' : ''}`;
    badge.textContent = problems.length
      ? `${problems.length} conflict${problems.length > 1 ? 's' : ''}`
      : `${changed.length} rename${changed.length === 1 ? '' : 's'} planned`;
    applyBtn.disabled = problems.length > 0 || changed.length === 0;
    applyBtn.textContent = changed.length ? `Rename ${changed.length} file${changed.length === 1 ? '' : 's'}` : 'Rename files';
  }

  const refreshPlan = debounce(async () => {
    if (!state.folder) return;
    try {
      state.rows = await ctx.call('rename_plan', { folder: state.folder, opts: options() });
      $('#rnResult', root).hidden = true;
      renderPlan();
    } catch (err) {
      state.rows = [];
      renderPlan();
    }
  }, 180);

  function refreshNumbering() {
    const on = $('#rnNumbering', root).checked;
    $('#rnNumBox', root).style.opacity = on ? '1' : '0.45';
    ['#rnStart', '#rnStep', '#rnPad', '#rnSep', '#rnPos'].forEach((id) => ($(id, root).disabled = !on));
  }

  $('#rnPick', root).addEventListener('click', async () => {
    const folder = await ctx.pickFolder('Choose a folder to rename files in');
    if (!folder) return;
    state.folder = folder;
    folderInput.value = folder;
    await refreshPlan();
  });

  ['#rnFind', '#rnRepl', '#rnPrefix', '#rnSuffix', '#rnStart', '#rnStep', '#rnPad', '#rnSep'].forEach((id) =>
    $(id, root).addEventListener('input', refreshPlan)
  );
  ['#rnCase', '#rnNumbering', '#rnPos'].forEach((id) => $(id, root).addEventListener('change', refreshPlan));
  $('#rnNumbering', root).addEventListener('change', refreshNumbering);

  applyBtn.addEventListener('click', () =>
    ctx.busy(applyBtn, async () => {
      if (!state.folder || state.rows.some((r) => r.status !== 'ok')) return;
      try {
        const done = await ctx.call('rename_apply', { folder: state.folder, rows: state.rows });
        const box = $('#rnResult', root);
        box.hidden = false;
        box.innerHTML = done.length
          ? `<pre class="log">${done.map(([o, n]) => `<span class="ok">✓</span> ${esc(basename(o))} → ${esc(basename(n))}`).join('\n')}</pre>`
          : '<span class="hint">Nothing needed renaming.</span>';
        ctx.toast(`Renamed ${done.length} file${done.length === 1 ? '' : 's'}`, 'ok');
        state.rows = await ctx.call('rename_plan', { folder: state.folder, opts: options() });
        renderPlan();
        box.hidden = false;
      } catch (err) {
        const box = $('#rnResult', root);
        box.hidden = false;
        box.innerHTML = `<span class="hint err">${esc(typeof err === 'string' ? err : err?.message || String(err))}</span>`;
      }
    })
  );

  refreshNumbering();
  rememberTool('rename');
}

// =====================================================================
// Passwords & Hashes
// =====================================================================
export async function passwords(root, ctx) {
  const algos = await ctx.call('hash_algorithms');
  const state = { file: '' };

  root.innerHTML = `
    <div class="page">
      <div class="grid-2">
        <div class="card">
          <div class="card-title"><span class="num">1</span> Password generator</div>
          <div class="slider-row">
            <div class="top"><span>Length</span><b id="pwLenVal">20</b></div>
            <input type="range" id="pwLen" min="6" max="64" step="1" value="20" />
          </div>
          <div class="row">
            <label class="check"><input type="checkbox" id="pwUpper" checked /> A–Z</label>
            <label class="check"><input type="checkbox" id="pwLower" checked /> a–z</label>
            <label class="check"><input type="checkbox" id="pwDigits" checked /> 0–9</label>
            <label class="check"><input type="checkbox" id="pwSymbols" checked /> !@#…</label>
            <label class="check"><input type="checkbox" id="pwAmbiguous" /> Avoid look-alikes (0OoIl1)</label>
          </div>
          <div class="row">
            <button class="btn primary" id="pwGen" type="button">Generate password</button>
            <button class="btn" id="pwCopy" type="button">Copy</button>
          </div>
          <div class="result-box mono" id="pwOut" style="font-size:15px">—</div>
          <div>
            <div class="progress" style="height:6px"><i id="pwStrengthBar" style="width:0%"></i></div>
            <p class="hint" id="pwStrength" style="margin-top:5px">Strength: —</p>
          </div>
        </div>

        <div class="card">
          <div class="card-title"><span class="num">2</span> Passphrase</div>
          <div class="slider-row">
            <div class="top"><span>Words</span><b id="ppWordsVal">4</b></div>
            <input type="range" id="ppWords" min="2" max="12" step="1" value="4" />
          </div>
          <div class="row">
            <div class="field" style="flex:0 0 120px"><label for="ppSep">Separator</label><input type="text" id="ppSep" value="-" maxlength="3" /></div>
            <label class="check" style="margin-top:20px"><input type="checkbox" id="ppCap" /> Capitalise</label>
            <label class="check" style="margin-top:20px"><input type="checkbox" id="ppNum" /> Add number</label>
          </div>
          <div class="row">
            <button class="btn primary" id="ppGen" type="button">Generate passphrase</button>
            <button class="btn" id="ppCopy" type="button">Copy</button>
          </div>
          <div class="result-box mono" id="ppOut" style="font-size:15px">—</div>
          <p class="hint">Words are drawn from a built-in list — easy to remember, hard to guess.</p>
        </div>
      </div>

      <div class="card">
        <div class="card-title"><span class="num">3</span> Hashing &amp; checksums</div>
        <div class="grid-2">
          <div class="stack">
            <div class="field">
              <label for="hAlgo">Algorithm</label>
              <select id="hAlgo">${algos.map((a) => `<option value="${esc(a)}">${esc(a.toUpperCase().replace('_', '-'))}</option>`).join('')}</select>
            </div>
            <div class="field">
              <label for="hText">Hash text</label>
              <textarea id="hText" rows="3" class="mono" placeholder="Paste text to hash…" spellcheck="false"></textarea>
            </div>
            <div class="row">
              <button class="btn" id="hTextBtn" type="button">Hash text</button>
              <button class="btn small" id="hTextCopy" type="button">Copy</button>
            </div>
            <div class="result-box mono" id="hTextOut" style="font-size:12px">—</div>
          </div>
          <div class="stack">
            <div class="field">
              <label>Hash a file</label>
              <div class="row" style="flex-wrap:nowrap">
                <input type="text" id="hFile" class="grow" placeholder="No file chosen" readonly />
                <button class="btn small" id="hPick" type="button">Choose…</button>
              </div>
            </div>
            <div class="row">
              <button class="btn" id="hFileBtn" type="button" disabled>Hash file</button>
              <button class="btn small" id="hFileCopy" type="button">Copy</button>
            </div>
            <div class="result-box mono" id="hFileOut" style="font-size:12px">—</div>
            <hr class="divider" />
            <div class="field">
              <label for="hExpected">Verify a checksum</label>
              <div class="row" style="flex-wrap:nowrap">
                <input type="text" id="hExpected" class="grow mono" placeholder="Paste expected hash…" spellcheck="false" />
                <button class="btn small" id="hVerify" type="button" disabled>Verify</button>
              </div>
            </div>
            <span class="badge" id="hVerifyBadge" hidden></span>
          </div>
        </div>
      </div>
    </div>`;

  // --- password ---
  const pwOut = $('#pwOut', root);
  async function makePassword() {
    try {
      const pw = await ctx.call('password_generate', {
        length: Number($('#pwLen', root).value), upper: $('#pwUpper', root).checked, lower: $('#pwLower', root).checked,
        digits: $('#pwDigits', root).checked, symbols: $('#pwSymbols', root).checked, avoidAmbiguous: $('#pwAmbiguous', root).checked,
      });
      pwOut.textContent = pw;
      const [score, label] = await ctx.invoke('password_strength', { password: pw });
      const bar = $('#pwStrengthBar', root);
      bar.style.width = `${score}%`;
      bar.style.background = score < 40 ? 'var(--rose)' : score < 70 ? 'var(--accent)' : 'var(--green)';
      $('#pwStrength', root).textContent = `Strength: ${label} (${score}/100 estimated score)`;
    } catch (err) {
      pwOut.textContent = '—';
      $('#pwStrength', root).textContent = typeof err === 'string' ? err : err?.message || String(err);
    }
  }
  $('#pwLen', root).addEventListener('input', () => ($('#pwLenVal', root).textContent = $('#pwLen', root).value));
  ['#pwUpper', '#pwLower', '#pwDigits', '#pwSymbols', '#pwAmbiguous'].forEach((id) => $(id, root).addEventListener('change', makePassword));
  $('#pwGen', root).addEventListener('click', () => ctx.busy($('#pwGen', root), makePassword));
  $('#pwCopy', root).addEventListener('click', () => pwOut.textContent !== '—' && ctx.copy(pwOut.textContent));

  // --- passphrase ---
  const ppOut = $('#ppOut', root);
  const makePassphrase = async () => {
    try {
      ppOut.textContent = await ctx.call('password_passphrase', {
        words: Number($('#ppWords', root).value), separator: $('#ppSep', root).value || '-',
        capitalize: $('#ppCap', root).checked, addNumber: $('#ppNum', root).checked,
      });
    } catch (err) {
      ppOut.textContent = '—';
    }
  };
  $('#ppWords', root).addEventListener('input', () => ($('#ppWordsVal', root).textContent = $('#ppWords', root).value));
  ['#ppSep', '#ppCap', '#ppNum'].forEach((id) => $(id, root).addEventListener('change', makePassphrase));
  $('#ppSep', root).addEventListener('input', debounce(makePassphrase, 300));
  $('#ppGen', root).addEventListener('click', () => ctx.busy($('#ppGen', root), makePassphrase));
  $('#ppCopy', root).addEventListener('click', () => ppOut.textContent !== '—' && ctx.copy(ppOut.textContent));

  // --- hashing ---
  const algo = () => $('#hAlgo', root).value;
  $('#hTextBtn', root).addEventListener('click', () =>
    ctx.busy($('#hTextBtn', root), async () => {
      try {
        $('#hTextOut', root).textContent = await ctx.call('hash_text', { text: $('#hText', root).value, algorithm: algo() });
      } catch {
        /* toast shown */
      }
    })
  );
  $('#hTextCopy', root).addEventListener('click', () => {
    const t = $('#hTextOut', root).textContent;
    if (t && t !== '—') ctx.copy(t);
  });
  $('#hPick', root).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Choose a file to hash', [FILTERS.all], false);
    if (paths?.[0]) {
      state.file = paths[0];
      $('#hFile', root).value = paths[0];
      $('#hFileBtn', root).disabled = false;
      $('#hVerify', root).disabled = false;
      $('#hVerifyBadge', root).hidden = true;
    }
  });
  $('#hFileBtn', root).addEventListener('click', () =>
    ctx.busy($('#hFileBtn', root), async () => {
      const jobId = uid('hash');
      ctx.startJob(jobId, `Hashing ${basename(state.file)}…`);
      try {
        const digest = await ctx.call('hash_file', { jobId, path: state.file, algorithm: algo() });
        $('#hFileOut', root).textContent = digest;
        $('#hVerifyBadge', root).hidden = true;
      } catch {
        /* toast shown */
      } finally {
        ctx.endJob(jobId);
      }
    })
  );
  $('#hFileCopy', root).addEventListener('click', () => {
    const t = $('#hFileOut', root).textContent;
    if (t && t !== '—') ctx.copy(t);
  });
  $('#hVerify', root).addEventListener('click', () =>
    ctx.busy($('#hVerify', root), async () => {
      const expected = $('#hExpected', root).value.trim();
      if (!state.file || !expected) {
        ctx.toast('Choose a file and paste the expected hash first', 'info');
        return;
      }
      try {
        const ok = await ctx.call('checksum_verify', { path: state.file, expected, algorithm: algo() });
        const b = $('#hVerifyBadge', root);
        b.hidden = false;
        b.className = `badge ${ok ? 'ok' : 'err'}`;
        b.textContent = ok ? '✓ Checksum matches' : '✗ Checksum does not match';
      } catch {
        /* toast shown */
      }
    })
  );

  makePassword();
  makePassphrase();
  wireRanges(root);
  rememberTool('passwords');
}

// =====================================================================
// Cryptography
// =====================================================================
export async function crypto(root, ctx) {
  const state = { encFile: '', decFile: '' };

  root.innerHTML = `
    <div class="page">
      <div class="grid-2">
        <div class="card">
          <div class="card-title"><span class="num">1</span> Encrypt / decrypt text</div>
          <div class="field">
            <label for="crPass">Password</label>
            <input type="password" id="crPass" placeholder="Used to derive an AES-256 key with Argon2id" autocomplete="new-password" />
          </div>
          <div class="grid-2">
            <div class="field">
              <label for="crPlain">Plain text</label>
              <textarea id="crPlain" rows="6" spellcheck="false" placeholder="Secret message…"></textarea>
            </div>
            <div class="field">
              <label for="crCipher">Encrypted payload</label>
              <textarea id="crCipher" rows="6" class="mono" spellcheck="false" placeholder="tbxc1:…"></textarea>
            </div>
          </div>
          <div class="row">
            <button class="btn primary" id="crEncrypt" type="button">Encrypt →</button>
            <button class="btn" id="crDecrypt" type="button">← Decrypt</button>
            <button class="btn small ghost" id="crCopyCipher" type="button">Copy payload</button>
          </div>
          <p class="hint">AES-256-GCM with a fresh random salt and nonce every time. The payload is self-contained; you only need the password to decrypt it. Wrong passwords and tampered data are detected.</p>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">2</span> Encrypt / decrypt a file</div>
            <div class="field">
              <label for="crFilePass">Password</label>
              <input type="password" id="crFilePass" placeholder="File encryption password" autocomplete="new-password" />
            </div>
            <div class="row">
              <button class="btn" id="crEncFile" type="button">Encrypt file…</button>
              <button class="btn" id="crDecFile" type="button">Decrypt file…</button>
            </div>
            <div id="crFileOut" class="result-box" hidden></div>
            <p class="hint">Encrypted files use the <span class="mono">.tbx</span> extension. Keep the password safe — there is no recovery.</p>
          </div>

          <div class="card">
            <div class="card-title"><span class="num">3</span> Random tokens</div>
            <div class="slider-row">
              <div class="top"><span>Length</span><b id="crTokLenVal">32 bytes</b></div>
              <input type="range" id="crTokLen" min="8" max="96" step="1" value="32" />
            </div>
            <div class="row">
              <button class="btn small" id="crTokGen" type="button">Generate token</button>
              <button class="btn small" id="crTokCopy" type="button">Copy</button>
            </div>
            <div class="result-box mono" id="crTok" style="font-size:12px">—</div>
            <p class="hint">URL-safe, unpadded base64 from the OS cryptographic random source.</p>
          </div>
        </div>
      </div>

      <div class="card">
        <div class="card-title"><span class="num">4</span> Ed25519 keys &amp; signatures</div>
        <div class="row">
          <button class="btn" id="crKeyGen" type="button">Generate key pair</button>
          <span class="hint">Keys are shown once — copy and store them somewhere safe.</span>
        </div>
        <div class="grid-2">
          <div class="field">
            <div class="field-label">Public key <button class="link" id="crCopyPub" type="button">copy</button></div>
            <textarea id="crPub" rows="3" class="mono" spellcheck="false" placeholder="Public key (base64)"></textarea>
          </div>
          <div class="field">
            <div class="field-label">Secret key <button class="link" id="crCopySec" type="button">copy</button></div>
            <textarea id="crSec" rows="3" class="mono" spellcheck="false" placeholder="Secret key (base64)" style="color:var(--rose)"></textarea>
          </div>
        </div>
        <div class="grid-2">
          <div class="field">
            <label for="crMsg">Message</label>
            <textarea id="crMsg" rows="3" spellcheck="false" placeholder="Message to sign or verify…"></textarea>
            <div class="row">
              <button class="btn small" id="crSign" type="button">Sign with secret key</button>
              <button class="btn small" id="crVerify" type="button">Verify with public key</button>
              <span class="badge" id="crSigBadge" hidden></span>
            </div>
          </div>
          <div class="field">
            <div class="field-label">Signature <button class="link" id="crCopySig" type="button">copy</button></div>
            <textarea id="crSig" rows="4" class="mono" spellcheck="false" placeholder="Signature (base64)"></textarea>
          </div>
        </div>
      </div>
    </div>`;

  const pass = $('#crPass', root), plain = $('#crPlain', root), cipher = $('#crCipher', root);

  $('#crEncrypt', root).addEventListener('click', () =>
    ctx.busy($('#crEncrypt', root), async () => {
      if (!pass.value) {
        ctx.toast('Enter a password first', 'info');
        return;
      }
      try {
        cipher.value = await ctx.call('crypto_encrypt_text', { password: pass.value, text: plain.value });
        ctx.toast('Encrypted', 'ok', 1600);
      } catch {
        /* toast shown */
      }
    })
  );
  $('#crDecrypt', root).addEventListener('click', () =>
    ctx.busy($('#crDecrypt', root), async () => {
      if (!pass.value) {
        ctx.toast('Enter the password first', 'info');
        return;
      }
      try {
        plain.value = await ctx.call('crypto_decrypt_text', { password: pass.value, payload: cipher.value.trim() });
        ctx.toast('Decrypted', 'ok', 1600);
      } catch {
        /* toast shown with the reason */
      }
    })
  );
  $('#crCopyCipher', root).addEventListener('click', () => cipher.value && ctx.copy(cipher.value));

  $('#crEncFile', root).addEventListener('click', () =>
    ctx.busy($('#crEncFile', root), async () => {
      const pw = $('#crFilePass', root).value;
      if (!pw) {
        ctx.toast('Enter a file password first', 'info');
        return;
      }
      const src = (await ctx.pickFiles('Choose a file to encrypt', [FILTERS.all], false))?.[0];
      if (!src) return;
      const dst = await ctx.pickSave('Save encrypted file as', `${basename(src)}.tbx`, [['Toolbox encrypted file', 'tbx']]);
      if (!dst) return;
      const jobId = uid('enc');
      ctx.startJob(jobId, `Encrypting ${basename(src)}…`);
      try {
        const saved = await ctx.call('crypto_encrypt_file', { jobId, password: pw, src, dst });
        showFileResult(root, saved, 'Encrypted');
        ctx.toast('File encrypted', 'ok');
      } catch {
        /* toast shown */
      } finally {
        ctx.endJob(jobId);
      }
    })
  );
  $('#crDecFile', root).addEventListener('click', () =>
    ctx.busy($('#crDecFile', root), async () => {
      const pw = $('#crFilePass', root).value;
      if (!pw) {
        ctx.toast('Enter the file password first', 'info');
        return;
      }
      const src = (await ctx.pickFiles('Choose a .tbx file to decrypt', [['Toolbox encrypted file', 'tbx'], ['All files', '*']], false))?.[0];
      if (!src) return;
      const suggested = src.toLowerCase().endsWith('.tbx') ? basename(src).slice(0, -4) : `${stem(src)}.decrypted`;
      const dst = await ctx.pickSave('Save decrypted file as', suggested, [['All files', '*']]);
      if (!dst) return;
      const jobId = uid('dec');
      ctx.startJob(jobId, `Decrypting ${basename(src)}…`);
      try {
        const saved = await ctx.call('crypto_decrypt_file', { jobId, password: pw, src, dst });
        showFileResult(root, saved, 'Decrypted');
        ctx.toast('File decrypted', 'ok');
      } catch {
        /* toast shown */
      } finally {
        ctx.endJob(jobId);
      }
    })
  );

  const tokLen = $('#crTokLen', root);
  tokLen.addEventListener('input', () => ($('#crTokLenVal', root).textContent = `${tokLen.value} bytes`));
  const makeToken = async () => {
    try {
      $('#crTok', root).textContent = await ctx.call('crypto_random_token', { bytes: Number(tokLen.value) });
    } catch {
      /* toast shown */
    }
  };
  $('#crTokGen', root).addEventListener('click', () => ctx.busy($('#crTokGen', root), makeToken));
  $('#crTokCopy', root).addEventListener('click', () => {
    const t = $('#crTok', root).textContent;
    if (t && t !== '—') ctx.copy(t);
  });

  $('#crKeyGen', root).addEventListener('click', () =>
    ctx.busy($('#crKeyGen', root), async () => {
      try {
        const kp = await ctx.call('crypto_keypair');
        $('#crPub', root).value = kp.public_key;
        $('#crSec', root).value = kp.secret_key;
        $('#crSigBadge', root).hidden = true;
        ctx.toast('Key pair generated', 'ok');
      } catch {
        /* toast shown */
      }
    })
  );
  $('#crCopyPub', root).addEventListener('click', () => $('#crPub', root).value && ctx.copy($('#crPub', root).value));
  $('#crCopySec', root).addEventListener('click', () => $('#crSec', root).value && ctx.copy($('#crSec', root).value));
  $('#crCopySig', root).addEventListener('click', () => $('#crSig', root).value && ctx.copy($('#crSig', root).value));

  $('#crSign', root).addEventListener('click', () =>
    ctx.busy($('#crSign', root), async () => {
      if (!$('#crSec', root).value.trim()) {
        ctx.toast('Generate or paste a secret key first', 'info');
        return;
      }
      try {
        $('#crSig', root).value = await ctx.call('crypto_sign', { secretKey: $('#crSec', root).value.trim(), message: $('#crMsg', root).value });
        $('#crSigBadge', root).hidden = true;
        ctx.toast('Message signed', 'ok', 1600);
      } catch {
        /* toast shown */
      }
    })
  );
  $('#crVerify', root).addEventListener('click', () =>
    ctx.busy($('#crVerify', root), async () => {
      try {
        const ok = await ctx.call('crypto_verify', {
          publicKey: $('#crPub', root).value.trim(), message: $('#crMsg', root).value, signature: $('#crSig', root).value.trim(),
        });
        const b = $('#crSigBadge', root);
        b.hidden = false;
        b.className = `badge ${ok ? 'ok' : 'err'}`;
        b.textContent = ok ? '✓ Signature is valid' : '✗ Signature does not match';
      } catch {
        /* toast shown */
      }
    })
  );

  makeToken();
  wireRanges(root);
  rememberTool('crypto');

  function showFileResult(pageRoot, path, verb) {
    const box = $('#crFileOut', pageRoot);
    box.hidden = false;
    box.innerHTML = `<div class="row spread"><span><b>${esc(verb)}:</b> <span class="mono" style="word-break:break-all">${esc(path)}</span></span><button class="btn small" id="crFileOpen" type="button">Open folder</button></div>`;
    $('#crFileOpen', box).addEventListener('click', () => ctx.openPath(dirOf(path)));
  }
}

// =====================================================================
// Random Picker
// =====================================================================
export async function random(root, ctx) {
  const state = { last: [] };

  root.innerHTML = `
    <div class="page">
      <div class="grid-2 wide-left">
        <div class="card">
          <div class="card-title"><span class="num">1</span> Your list</div>
          <textarea id="rdList" rows="11" placeholder="One item per line, e.g.&#10;Alice&#10;Bob&#10;Charlie&#10;Dana" spellcheck="false"></textarea>
          <div class="grid-3">
            <div class="field">
              <label for="rdCount">How many to pick</label>
              <input type="number" id="rdCount" value="1" min="1" step="1" />
            </div>
            <div class="field" style="justify-content:flex-end">
              <label class="check" style="margin-bottom:8px"><input type="checkbox" id="rdUnique" checked /> No repeats</label>
            </div>
            <div class="field" style="justify-content:flex-end">
              <span class="hint" id="rdMeta" style="margin-bottom:8px"></span>
            </div>
          </div>
          <div class="row">
            <button class="btn primary" id="rdPick" type="button">Pick randomly</button>
            <button class="btn" id="rdShuffle" type="button">Shuffle list</button>
            <button class="btn ghost" id="rdClear" type="button">Clear</button>
          </div>
          <p class="hint">Every pick uses the operating system's cryptographic random source — fair and unbiased.</p>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-title"><span class="num">2</span> Result</div>
            <div id="rdResult" class="result-box" style="min-height:70px"><span class="hint">The picked item(s) will be highlighted here.</span></div>
            <div class="row" id="rdResultActions" hidden>
              <button class="btn small" id="rdCopy" type="button">Copy result</button>
            </div>
          </div>
          <div class="card">
            <div class="card-title"><span class="num">3</span> Quick toss</div>
            <div class="row">
              <button class="btn" id="rdCoin" type="button">Flip a coin</button>
              <span class="badge" id="rdCoinOut" hidden></span>
            </div>
            <div class="row" style="margin-top:4px">
              <div class="field" style="width:92px"><label for="rdSides">Sides</label><input type="number" id="rdSides" value="6" min="2" max="1000" /></div>
              <div class="field" style="width:92px"><label for="rdDice">Dice</label><input type="number" id="rdDice" value="2" min="1" max="20" /></div>
              <button class="btn" id="rdRoll" type="button" style="margin-top:22px">Roll dice</button>
              <span class="badge" id="rdRollOut" hidden></span>
            </div>
          </div>
        </div>
      </div>
    </div>`;

  const listInput = $('#rdList', root);
  const resultEl = $('#rdResult', root);

  function items() {
    return listInput.value.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
  }

  function refreshMeta() {
    const n = items().length;
    $('#rdMeta', root).textContent = n ? `${n} item${n === 1 ? '' : 's'}` : 'List is empty';
    const count = $('#rdCount', root);
    count.max = Math.max(1, n);
    if (Number(count.value) > Math.max(1, n)) count.value = Math.max(1, n);
  }
  listInput.addEventListener('input', refreshMeta);

  function showPicked(picked, note = '') {
    state.last = picked;
    resultEl.innerHTML = picked.length
      ? `${picked.map((p) => `<span class="badge warn" style="font-size:14px;padding:6px 12px;margin:4px 6px 4px 0">${esc(p)}</span>`).join('')}${note ? `<div class="hint" style="margin-top:6px">${esc(note)}</div>` : ''}`
      : '<span class="hint">Nothing was picked.</span>';
    $('#rdResultActions', root).hidden = !picked.length;
  }

  $('#rdPick', root).addEventListener('click', () =>
    ctx.busy($('#rdPick', root), async () => {
      const list = items();
      if (!list.length) {
        ctx.toast('Add at least one item to the list', 'info');
        return;
      }
      const count = Math.max(1, Number($('#rdCount', root).value) || 1);
      const unique = $('#rdUnique', root).checked;
      try {
        const picked = await ctx.call('random_pick', { items: list, count, unique });
        showPicked(picked, `${count} of ${list.length} picked${unique ? ', no repeats' : ''}`);
      } catch {
        /* toast shown */
      }
    })
  );

  $('#rdShuffle', root).addEventListener('click', () =>
    ctx.busy($('#rdShuffle', root), async () => {
      const list = items();
      if (list.length < 2) {
        ctx.toast('Add at least two items to shuffle', 'info');
        return;
      }
      try {
        const shuffled = await ctx.call('random_shuffle', { items: list });
        listInput.value = shuffled.join('\n');
        refreshMeta();
        showPicked(shuffled.slice(0, Math.min(shuffled.length, 5)), shuffled.length > 5 ? `Shuffled order — showing the first 5 of ${shuffled.length}` : 'Shuffled order');
      } catch {
        /* toast shown */
      }
    })
  );

  $('#rdClear', root).addEventListener('click', () => {
    listInput.value = '';
    refreshMeta();
    showPicked([]);
    resultEl.innerHTML = '<span class="hint">The picked item(s) will be highlighted here.</span>';
  });

  $('#rdCopy', root).addEventListener('click', () => state.last.length && ctx.copy(state.last.join('\n')));

  $('#rdCoin', root).addEventListener('click', () =>
    ctx.busy($('#rdCoin', root), async () => {
      try {
        const heads = await ctx.call('random_coin');
        const b = $('#rdCoinOut', root);
        b.hidden = false;
        b.className = 'badge warn';
        b.style.fontSize = '14px';
        b.textContent = heads ? 'Heads' : 'Tails';
      } catch {
        /* toast shown */
      }
    })
  );

  $('#rdRoll', root).addEventListener('click', () =>
    ctx.busy($('#rdRoll', root), async () => {
      try {
        const rolls = await ctx.call('random_dice', { sides: Number($('#rdSides', root).value) || 6, count: Number($('#rdDice', root).value) || 1 });
        const b = $('#rdRollOut', root);
        b.hidden = false;
        b.className = 'badge warn';
        b.style.fontSize = '14px';
        b.textContent = `${rolls.join(' + ')}${rolls.length > 1 ? ` = ${rolls.reduce((a, c) => a + c, 0)}` : ''}`;
      } catch {
        /* toast shown */
      }
    })
  );

  refreshMeta();
  rememberTool('random');
}

// =====================================================================
// Archive Manager
// =====================================================================
export async function archive(root, ctx) {
  const state = { sources: [], archivePath: '', entries: [], destDir: '' };

  root.innerHTML = `
    <div class="page">
      <div class="grid-2">
        <div class="card">
          <div class="card-title"><span class="num">1</span> Create an archive</div>
          <div id="arDrop"></div>
          <div class="row">
            <button class="btn small" id="arAddFiles" type="button">Add files…</button>
            <button class="btn small" id="arAddFolder" type="button">Add folder…</button>
            <button class="btn small ghost" id="arClear" type="button">Clear</button>
          </div>
          <div class="file-list" id="arSources"><p class="hint">No files or folders added yet.</p></div>
          <div class="field">
            <label>Archive format &amp; destination</label>
            <div class="row" style="flex-wrap:nowrap">
              <input type="text" id="arDest" class="grow" placeholder="Choose where to save the archive…" readonly />
              <button class="btn small" id="arPickDest" type="button">Save as…</button>
            </div>
          </div>
          <button class="btn primary" id="arCreate" type="button" disabled>Create archive</button>
          <p class="hint">ZIP, TAR and TAR.GZ are supported. TAR.BZ2 / TAR.XZ can be opened and extracted, but not created in this build.</p>
          <div id="arCreateOut" class="result-box" hidden></div>
        </div>

        <div class="card">
          <div class="card-title"><span class="num">2</span> Open &amp; extract an archive</div>
          <div class="field">
            <label>Archive file</label>
            <div class="row" style="flex-wrap:nowrap">
              <input type="text" id="arPath" class="grow" placeholder="Choose a .zip, .tar or .tar.gz file…" readonly />
              <button class="btn small" id="arPickArchive" type="button">Choose…</button>
            </div>
          </div>
          <div class="card-head">
            <span class="hint" id="arMeta">No archive selected</span>
            <button class="btn small" id="arListBtn" type="button" disabled>Refresh list</button>
          </div>
          <div class="file-list" id="arEntries" style="max-height:240px"></div>
          <div class="field">
            <label>Extract into</label>
            <div class="row" style="flex-wrap:nowrap">
              <input type="text" id="arDestDir" class="grow" placeholder="Choose an empty folder…" readonly />
              <button class="btn small" id="arPickDir" type="button">Choose…</button>
            </div>
          </div>
          <button class="btn primary" id="arExtract" type="button" disabled>Extract here</button>
          <div id="arExtractOut" class="result-box" hidden></div>
          <p class="hint">Extraction rejects entries that try to escape the target folder (path traversal).</p>
        </div>
      </div>
    </div>`;

  const srcList = $('#arSources', root);
  const createBtn = $('#arCreate', root);

  function renderSources() {
    renderFileList(srcList, state.sources, {
      empty: 'No files or folders added yet.',
      showMeta: (p) => (state.sources.includes(p) && !extOf(p) ? 'folder' : ''),
      onRemove: (i) => {
        state.sources.splice(i, 1);
        renderSources();
      },
    });
    createBtn.disabled = !state.sources.length || !$('#arDest', root).value;
  }

  function addSources(paths) {
    for (const p of paths) if (!state.sources.includes(p)) state.sources.push(p);
    renderSources();
  }

  const dropHost = $('#arDrop', root);
  dropHost.innerHTML = dropZone('Drop files or folders here', 'They will be added to the new archive', 'arDropZone');
  $('#arDropZone', dropHost).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Choose files to archive', [FILTERS.all]);
    if (paths?.length) addSources(paths);
  });
  ctx.onDrop((paths) => addSources(paths));

  $('#arAddFiles', root).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Choose files to archive', [FILTERS.all]);
    if (paths?.length) addSources(paths);
  });
  $('#arAddFolder', root).addEventListener('click', async () => {
    const folder = await ctx.pickFolder('Choose a folder to add');
    if (folder) addSources([folder]);
  });
  $('#arClear', root).addEventListener('click', () => {
    state.sources = [];
    renderSources();
  });

  const DEST_FILTERS = [['ZIP archive', 'zip'], ['TAR.GZ archive', 'tar.gz', 'tgz'], ['TAR archive', 'tar']];

  function syncExt(dest) {
    const lower = dest.toLowerCase();
    if (lower.endsWith('.zip') || lower.endsWith('.tar') || lower.endsWith('.tar.gz') || lower.endsWith('.tgz')) return dest;
    return `${dest}.zip`;
  }

  $('#arPickDest', root).addEventListener('click', async () => {
    const dest = await ctx.pickSave('Save archive as', 'archive.zip', DEST_FILTERS);
    if (!dest) return;
    $('#arDest', root).value = syncExt(dest);
    createBtn.disabled = !state.sources.length;
  });

  createBtn.addEventListener('click', () =>
    ctx.busy(createBtn, async () => {
      const dest = $('#arDest', root).value.trim();
      if (!dest) return;
      const jobId = uid('arc');
      ctx.startJob(jobId, `Creating ${basename(dest)}…`);
      try {
        const saved = await ctx.call('archive_create', { jobId, sources: state.sources, dest });
        const box = $('#arCreateOut', root);
        box.hidden = false;
        box.innerHTML = `<div class="row spread"><span class="mono" style="word-break:break-all">${esc(saved)}</span><button class="btn small" id="arOpenOut" type="button">Open folder</button></div>`;
        $('#arOpenOut', box).addEventListener('click', () => ctx.openPath(dirOf(saved)));
        ctx.toast('Archive created', 'ok');
      } catch (err) {
        const box = $('#arCreateOut', root);
        box.hidden = false;
        box.innerHTML = `<span class="hint err">${esc(typeof err === 'string' ? err : err?.message || String(err))}</span>`;
      } finally {
        ctx.endJob(jobId);
      }
    })
  );

  // --- open / extract ---
  const entriesHost = $('#arEntries', root);
  const extractBtn = $('#arExtract', root);

  async function loadArchive(path) {
    state.archivePath = path;
    $('#arPath', root).value = path;
    $('#arListBtn', root).disabled = false;
    extractBtn.disabled = !state.destDir;
    $('#arExtractOut', root).hidden = true;
    await refreshEntries();
    if (!state.destDir) {
      const target = joinPath(dirOf(path), stem(path).replace(/\.tar$/, '') + '_extracted');
      state.destDir = target;
      $('#arDestDir', root).value = target;
      extractBtn.disabled = false;
    }
  }

  async function refreshEntries() {
    if (!state.archivePath) return;
    try {
      state.entries = await ctx.call('archive_list', { path: state.archivePath });
      const total = state.entries.reduce((a, e) => a + (e.size || 0), 0);
      $('#arMeta', root).textContent = `${state.entries.length} entr${state.entries.length === 1 ? 'y' : 'ies'} · ${fmtBytes(total)} uncompressed`;
      entriesHost.innerHTML = '';
      for (const e of state.entries) {
        const row = document.createElement('div');
        row.className = 'file-item';
        row.innerHTML = `<span class="fname" title="${esc(e.name)}">${esc(e.is_dir ? e.name + '/' : e.name)}</span><span class="fmeta">${e.is_dir ? 'folder' : fmtBytes(e.size)}</span>`;
        entriesHost.appendChild(row);
      }
      if (!state.entries.length) entriesHost.innerHTML = '<p class="hint">This archive is empty.</p>';
    } catch (err) {
      entriesHost.innerHTML = `<p class="hint err">${esc(typeof err === 'string' ? err : err?.message || String(err))}</p>`;
      $('#arMeta', root).textContent = 'Could not read archive';
    }
  }

  $('#arPickArchive', root).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Choose an archive', [FILTERS.archives, FILTERS.all], false);
    if (paths?.[0]) {
      state.destDir = '';
      $('#arDestDir', root).value = '';
      await loadArchive(paths[0]);
    }
  });
  $('#arListBtn', root).addEventListener('click', () => ctx.busy($('#arListBtn', root), refreshEntries));
  $('#arPickDir', root).addEventListener('click', async () => {
    const dir = await ctx.pickFolder('Choose where to extract');
    if (dir) {
      state.destDir = dir;
      $('#arDestDir', root).value = dir;
      extractBtn.disabled = false;
    }
  });

  extractBtn.addEventListener('click', () =>
    ctx.busy(extractBtn, async () => {
      if (!state.archivePath || !state.destDir) return;
      const jobId = uid('extract');
      ctx.startJob(jobId, `Extracting ${basename(state.archivePath)}…`);
      try {
        const count = await ctx.call('archive_extract', { jobId, path: state.archivePath, destDir: state.destDir });
        const box = $('#arExtractOut', root);
        box.hidden = false;
        box.innerHTML = `<div class="row spread"><span>Extracted <b>${count}</b> file${count === 1 ? '' : 's'} to <span class="mono">${esc(state.destDir)}</span></span><button class="btn small" id="arOpenDir" type="button">Open folder</button></div>`;
        $('#arOpenDir', box).addEventListener('click', () => ctx.openPath(state.destDir));
        ctx.toast(`Extracted ${count} file${count === 1 ? '' : 's'}`, 'ok');
      } catch (err) {
        const box = $('#arExtractOut', root);
        box.hidden = false;
        box.innerHTML = `<span class="hint err">${esc(typeof err === 'string' ? err : err?.message || String(err))}</span>`;
      } finally {
        ctx.endJob(jobId);
      }
    })
  );

  renderSources();
  rememberTool('archive');
}
