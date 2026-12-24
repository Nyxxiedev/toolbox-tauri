// System pages: Speed Test and Stream Setup.

import { $, $$, esc, basename, dirOf, stem, extOf, uid, debounce } from '../util.js';
import { ICON } from '../registry.js';
import { rememberTool } from './home.js';

// =====================================================================
// Speed Test
// =====================================================================
export async function speedtest(root, ctx) {
  const HIST_KEY = 'toolbox.speedHistory';
  const state = { running: false, result: null };

  root.innerHTML = `
    <div class="page">
      <div class="card">
        <div class="card-head">
          <div class="card-title"><span class="num">1</span> Measure your connection</div>
          <button class="btn primary" id="stRun" type="button">Start speed test</button>
        </div>
        <p class="hint">Downloads a 10 MB sample, uploads a 5 MB sample and times several tiny requests against <span class="mono">speed.cloudflare.com</span>. Data usage is about 15 MB per run.</p>
        <div class="grid-2" style="grid-template-columns:repeat(4,minmax(0,1fr))">
          <div class="stat" style="padding:16px 18px"><span style="letter-spacing:.8px">DOWNLOAD</span><b id="stDown" style="font-size:28px;margin:4px 0 2px">—</b><span>Mbps</span></div>
          <div class="stat" style="padding:16px 18px"><span style="letter-spacing:.8px">UPLOAD</span><b id="stUp" style="font-size:28px;margin:4px 0 2px;color:var(--teal)">—</b><span>Mbps</span></div>
          <div class="stat" style="padding:16px 18px"><span style="letter-spacing:.8px">LATENCY</span><b id="stPing" style="font-size:28px;margin:4px 0 2px;color:var(--blue)">—</b><span>ms</span></div>
          <div class="stat" style="padding:16px 18px"><span style="letter-spacing:.8px">JITTER</span><b id="stJitter" style="font-size:28px;margin:4px 0 2px;color:var(--violet)">—</b><span>ms</span></div>
        </div>
        <div id="stMessage" class="hint"></div>
      </div>

      <div class="card">
        <div class="card-head">
          <div class="card-title">Recent results</div>
          <button class="btn small ghost" id="stClear" type="button">Clear</button>
        </div>
        <div id="stHistory"></div>
      </div>
    </div>`;

  const runBtn = $('#stRun', root);

  const history = () => {
    try {
      return JSON.parse(localStorage.getItem(HIST_KEY) || '[]');
    } catch {
      return [];
    }
  };

  function renderHistory() {
    const items = history();
    const host = $('#stHistory', root);
    if (!items.length) {
      host.innerHTML = '<p class="hint">Your completed speed tests will be listed here.</p>';
      return;
    }
    host.innerHTML = items
      .map(
        (h) => `<div class="kv">
          <span>${esc(h.at || '')} · ${esc(h.server || 'Cloudflare')}</span>
          <b>↓ ${Number(h.download_mbps).toFixed(1)} Mbps · ↑ ${Number(h.upload_mbps).toFixed(1)} Mbps · ${Math.round(h.latency_ms)} ms</b>
        </div>`
      )
      .join('');
  }

  runBtn.addEventListener('click', () =>
    ctx.busy(runBtn, async () => {
      if (state.running) return;
      state.running = true;
      const jobId = uid('speed');
      ctx.startJob(jobId, 'Running speed test…');
      $('#stMessage', root).textContent = 'Measuring — this takes about 10–20 seconds.';
      try {
        const r = await ctx.call('speedtest_run', { jobId });
        state.result = r;
        $('#stDown', root).textContent = Number(r.download_mbps).toFixed(1);
        $('#stUp', root).textContent = Number(r.upload_mbps).toFixed(1);
        $('#stPing', root).textContent = Number(r.latency_ms).toFixed(0);
        $('#stJitter', root).textContent = Number(r.jitter_ms).toFixed(1);
        $('#stMessage', root).textContent = `Server: ${r.server || 'Cloudflare'} · ${new Date().toLocaleString()}`;
        const items = [{ ...r, at: new Date().toLocaleString() }, ...history()].slice(0, 8);
        try {
          localStorage.setItem(HIST_KEY, JSON.stringify(items));
        } catch {
          /* ignore */
        }
        renderHistory();
        ctx.toast('Speed test complete', 'ok');
      } catch (err) {
        $('#stMessage', root).innerHTML = `<span class="hint err">${esc(err?.message || err)}</span>`;
      } finally {
        state.running = false;
        ctx.endJob(jobId);
      }
    })
  );

  $('#stClear', root).addEventListener('click', () => {
    try {
      localStorage.removeItem(HIST_KEY);
    } catch {
      /* ignore */
    }
    renderHistory();
  });

  renderHistory();
  rememberTool('speedtest');
}

// =====================================================================
// Stream Setup
// =====================================================================
const APP_KEYS = ['name', 'command', 'args'];
const SETUP_KEYS = [
  'name', 'obs_profile', 'obs_collection', 'obs_scene', 'start_streaming', 'start_recording',
  'obs_extra_args', 'python_script', 'python_args', 'apps', 'enabled',
];

function normaliseSetup(raw, fallback) {
  const out = { ...fallback, ...(raw && typeof raw === 'object' ? raw : {}) };
  for (const k of ['name', 'obs_profile', 'obs_collection', 'obs_scene', 'obs_extra_args', 'python_script', 'python_args']) {
    if (typeof out[k] !== 'string') out[k] = '';
  }
  out.start_streaming = Boolean(out.start_streaming);
  out.start_recording = Boolean(out.start_recording);
  out.enabled = out.enabled !== false;
  if (!Array.isArray(out.apps)) out.apps = [];
  out.apps = out.apps.map((a) => ({
    name: typeof a?.name === 'string' ? a.name : '',
    command: typeof a?.command === 'string' ? a.command : '',
    args: typeof a?.args === 'string' ? a.args : '',
  }));
  delete out._fallback;
  for (const k of Object.keys(out)) if (!SETUP_KEYS.includes(k)) delete out[k];
  return out;
}

export async function stream(root, ctx) {
  const fallback = await ctx.call('stream_default_setup');
  let info = { found: false, profiles: [], collections: [] };
  try {
    info = await ctx.call('stream_obs_info');
  } catch {
    /* OBS discovery is best-effort */
  }
  info.collections = info.collections || [];

  let setups = [];
  try {
    const raw = await ctx.invoke('get_config');
    const saved = raw?.stream_setups;
    if (Array.isArray(saved) && saved.length) setups = saved.map((s) => normaliseSetup(s, fallback));
  } catch {
    /* first run */
  }
  if (!setups.length) setups = [normaliseSetup(fallback, fallback)];
  let index = 0;
  let steps = [];
  let lastSaved = '';

  root.innerHTML = `
    <div class="page">
      <div class="grid-2" style="grid-template-columns:270px minmax(0,1fr)">
        <div class="card" style="align-self:start">
          <div class="card-title">Setups</div>
          <div class="stack" id="stSetupList" style="gap:4px"></div>
          <div class="row" style="margin-top:4px">
            <button class="btn small" id="stNew" type="button">New</button>
            <button class="btn small" id="stDup" type="button">Duplicate</button>
            <button class="btn small danger" id="stDel" type="button">Delete</button>
          </div>
          <hr class="divider" />
          <p class="hint">Setups are saved automatically to your Toolbox config.</p>
          <span class="badge ${info.found ? 'ok' : 'warn'}" id="stObsBadge">${info.found ? 'OBS found' : 'OBS not found'}</span>
        </div>

        <div class="stack">
          <div class="card">
            <div class="card-head">
              <div class="card-title"><span class="num">1</span> OBS Studio</div>
              <label class="check"><input type="checkbox" id="fEnabled" checked /> Enabled</label>
            </div>
            <div class="field">
              <label for="fName">Setup name</label>
              <input type="text" id="fName" placeholder="e.g. Gaming, Chatting" autocomplete="off" />
            </div>
            <div class="grid-2">
              <div class="field">
                <label for="fProfile">Profile</label>
                <select id="fProfile"></select>
              </div>
              <div class="field">
                <label for="fCollection">Scene collection</label>
                <select id="fCollection"></select>
              </div>
            </div>
            <div class="grid-2">
              <div class="field">
                <label for="fScene">Scene</label>
                <select id="fScene"></select>
              </div>
              <div class="field">
                <label for="fExtra">Extra OBS arguments</label>
                <input type="text" id="fExtra" class="mono" placeholder="--minimize-to-tray" autocomplete="off" />
              </div>
            </div>
            <div class="row">
              <label class="check"><input type="checkbox" id="fStream" /> Start streaming</label>
              <label class="check"><input type="checkbox" id="fRecord" /> Start recording</label>
            </div>
            <p class="hint">Profiles, collections and scenes are read from your OBS config when available; you can type any name if it isn't listed.</p>
          </div>

          <div class="card">
            <div class="card-title"><span class="num">2</span> Script &amp; apps</div>
            <div class="field">
              <label for="fScript">Python script (optional)</label>
              <div class="row" style="flex-wrap:nowrap">
                <input type="text" id="fScript" class="grow mono" placeholder="/path/to/script.py" autocomplete="off" spellcheck="false" />
                <button class="btn small" id="pickScript" type="button">Browse…</button>
              </div>
            </div>
            <div class="field">
              <label for="fScriptArgs">Script arguments</label>
              <input type="text" id="fScriptArgs" class="mono" placeholder="--flag value" autocomplete="off" spellcheck="false" />
            </div>
            <hr class="divider" />
            <div class="card-head">
              <div class="card-title">Other apps to open</div>
              <button class="btn small" id="addApp" type="button">Add app</button>
            </div>
            <div id="appsList" class="stack" style="gap:6px"></div>
            <p class="hint">Each row has a label, the program to run (on PATH or a full path) and optional arguments, e.g. <span class="mono">discord</span> or <span class="mono">/usr/bin/firefox</span> with <span class="mono">https://example.com</span>.</p>
          </div>

          <div class="card">
            <div class="card-head">
              <div class="card-title"><span class="num">3</span> Launch</div>
              <div class="row">
                <button class="btn" id="stPlan" type="button">Preview plan</button>
                <button class="btn primary" id="stLaunch" type="button">Launch setup</button>
              </div>
            </div>
            <pre class="log" id="stLog">Nothing launched yet. Preview the plan to see exactly what will run.</pre>
          </div>
        </div>
      </div>
    </div>`;

  const f = {
    name: $('#fName', root), profile: $('#fProfile', root), collection: $('#fCollection', root), scene: $('#fScene', root),
    extra: $('#fExtra', root), stream: $('#fStream', root), record: $('#fRecord', root), script: $('#fScript', root),
    scriptArgs: $('#fScriptArgs', root), enabled: $('#fEnabled', root),
  };

  const current = () => setups[index];

  function options(select, list, value) {
    const vals = [...list];
    if (value && !vals.includes(value)) vals.unshift(value);
    if (!vals.length) vals.push('');
    select.innerHTML = vals
      .map((v) => `<option value="${esc(v)}">${esc(v || '— none / type in OBS —')}</option>`)
      .join('');
    select.value = value || vals[0] || '';
  }

  function scenesFor(collection) {
    const c = info.collections.find((x) => x.name === collection);
    return c?.scenes || [];
  }

  function renderList() {
    const host = $('#stSetupList', root);
    host.innerHTML = setups
      .map(
        (s, i) => `<button type="button" class="nav-item${i === index ? ' active' : ''}" data-i="${i}" style="width:100%">${ICON.stream}<span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(s.name || 'Untitled setup')}</span></button>`
      )
      .join('');
    host.querySelectorAll('button').forEach((b) =>
      b.addEventListener('click', () => {
        index = Number(b.dataset.i);
        renderList();
        loadForm();
      })
    );
  }

  function loadForm() {
    const s = current();
    f.name.value = s.name;
    f.enabled.checked = s.enabled;
    options(f.profile, info.profiles, s.obs_profile);
    options(f.collection, info.collections.map((c) => c.name), s.obs_collection);
    options(f.scene, scenesFor(s.obs_collection), s.obs_scene);
    f.extra.value = s.obs_extra_args;
    f.stream.checked = s.start_streaming;
    f.record.checked = s.start_recording;
    f.script.value = s.python_script;
    f.scriptArgs.value = s.python_args;
    renderApps();
    steps = [];
  }

  function renderApps() {
    const host = $('#appsList', root);
    const apps = current().apps;
    if (!apps.length) {
      host.innerHTML = '<p class="hint">No extra apps yet.</p>';
      return;
    }
    host.innerHTML = apps
      .map(
        (a, i) => `<div class="row" data-app="${i}" style="flex-wrap:nowrap">
          <input type="text" class="a-name" placeholder="Label" value="${esc(a.name)}" style="width:120px;flex:none" aria-label="App label" />
          <input type="text" class="a-cmd grow mono" placeholder="Program (e.g. discord)" value="${esc(a.command)}" spellcheck="false" aria-label="Program" />
          <input type="text" class="a-args mono" placeholder="Arguments" value="${esc(a.args)}" style="width:170px;flex:none" spellcheck="false" aria-label="Arguments" />
          <button class="btn small ghost danger-icon" type="button" title="Remove app" aria-label="Remove app" style="color:var(--rose)">✕</button>
        </div>`
      )
      .join('');
    host.querySelectorAll('[data-app]').forEach((row) => {
      const i = Number(row.dataset.app);
      row.querySelector('.a-name').addEventListener('input', (e) => (apps[i].name = e.target.value));
      row.querySelector('.a-cmd').addEventListener('input', (e) => (apps[i].command = e.target.value));
      row.querySelector('.a-args').addEventListener('input', (e) => (apps[i].args = e.target.value));
      row.querySelector('.danger-icon').addEventListener('click', () => {
        apps.splice(i, 1);
        renderApps();
        scheduleSave();
      });
    });
  }

  function collect() {
    const s = current();
    s.name = f.name.value.trim();
    s.enabled = f.enabled.checked;
    s.obs_profile = f.profile.value;
    s.obs_collection = f.collection.value;
    s.obs_scene = f.scene.value;
    s.obs_extra_args = f.extra.value.trim();
    s.start_streaming = f.stream.checked;
    s.start_recording = f.record.checked;
    s.python_script = f.script.value.trim();
    s.python_args = f.scriptArgs.value.trim();
    return s;
  }

  const persist = async () => {
    try {
      await ctx.invoke('set_config', { key: 'stream_setups', value: setups });
      lastSaved = JSON.stringify(setups);
    } catch (err) {
      ctx.toast('Could not save setups: ' + (typeof err === 'string' ? err : err?.message || String(err)), 'err');
    }
  };

  const scheduleSave = debounce(async () => {
    collect();
    await persist();
  }, 400);

  const onFieldChange = () => {
    collect();
    renderList();
    scheduleSave();
  };

  [
    f.name, f.extra, f.script, f.scriptArgs,
  ].forEach((el) => el.addEventListener('input', onFieldChange));
  [f.enabled, f.stream, f.record].forEach((el) => el.addEventListener('change', onFieldChange));
  f.profile.addEventListener('change', onFieldChange);
  f.collection.addEventListener('change', () => {
    const s = collect();
    s.obs_collection = f.collection.value;
    options(f.scene, scenesFor(f.collection.value), '');
    s.obs_scene = f.scene.value;
    scheduleSave();
  });
  f.scene.addEventListener('change', onFieldChange);

  $('#pickScript', root).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Choose a Python script', [['Python scripts', 'py'], ['All files', '*']], false);
    if (paths?.[0]) {
      f.script.value = paths[0];
      onFieldChange();
    }
  });

  $('#addApp', root).addEventListener('click', () => {
    current().apps.push({ name: '', command: '', args: '' });
    renderApps();
    scheduleSave();
  });

  $('#stNew', root).addEventListener('click', async () => {
    const base = normaliseSetup(fallback, fallback);
    base.name = `Setup ${setups.length + 1}`;
    setups.push(base);
    index = setups.length - 1;
    renderList();
    loadForm();
    await persist();
  });
  $('#stDup', root).addEventListener('click', async () => {
    const copy = normaliseSetup(JSON.parse(JSON.stringify(collect())), fallback);
    copy.name = `${copy.name || 'Setup'} copy`;
    setups.splice(index + 1, 0, copy);
    index += 1;
    renderList();
    loadForm();
    await persist();
  });
  $('#stDel', root).addEventListener('click', async () => {
    if (setups.length <= 1) {
      ctx.toast('Keep at least one setup', 'info');
      return;
    }
    setups.splice(index, 1);
    index = Math.max(0, index - 1);
    renderList();
    loadForm();
    await persist();
    ctx.toast('Setup deleted', 'ok');
  });

  function renderPlan(plan) {
    const log = $('#stLog', root);
    if (!plan.length) {
      log.textContent = 'Nothing to run — this setup is empty.';
      return;
    }
    log.innerHTML = plan
      .map((s, i) => `${i + 1}. ${esc(s.label)}\n   <span class="dim">${esc([s.program, ...(s.args || [])].join(' '))}</span>`)
      .join('\n');
  }

  $('#stPlan', root).addEventListener('click', () =>
    ctx.busy($('#stPlan', root), async () => {
      try {
        steps = await ctx.call('stream_build_plan', { setup: collect() });
        renderPlan(steps);
      } catch (err) {
        /* toast shown */
      }
    })
  );

  $('#stLaunch', root).addEventListener('click', () =>
    ctx.busy($('#stLaunch', root), async () => {
      try {
        const setup = collect();
        if (!setup.enabled) {
          ctx.toast('This setup is disabled', 'info');
          return;
        }
        await persist();
        steps = await ctx.call('stream_build_plan', { setup });
        renderPlan(steps);
        if (!steps.length) {
          ctx.toast('Nothing to launch', 'info');
          return;
        }
        const results = await ctx.call('stream_execute', { steps });
        if (results.length) {
          const log = $('#stLog', root);
          log.innerHTML += '\n\n' + results
            .map((r) => (r.ok ? `<span class="ok">✓</span> ${esc(r.label)}${r.detail ? ` — ${esc(r.detail)}` : ''}` : `<span class="err">✗</span> ${esc(r.label)} — ${esc(r.detail || 'failed')}`))
            .join('\n');
          const ok = results.filter((r) => r.ok).length;
          const bad = results.length - ok;
          ctx.toast(bad ? `${ok} started, ${bad} failed` : `Launched ${ok} item${ok === 1 ? '' : 's'}`, bad ? 'info' : 'ok');
        }
      } catch (err) {
        /* toast shown */
      }
    })
  );

  renderList();
  loadForm();
  rememberTool('stream');
}
