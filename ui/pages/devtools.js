import { $, esc, basename, dirOf } from '../util.js';
import { rememberTool } from './home.js';

export async function python(root, ctx) {
  let scriptPath = '';
  root.innerHTML = `
    <div class="page">
      <section class="card">
        <div class="card-head"><div><div class="card-title">Run a Python script</div><p class="hint">Select a local .py file. Arguments are passed as separate values, one per line.</p></div></div>
        <div class="row"><input id="pyScript" class="grow" type="text" readonly placeholder="Choose a Python script…" aria-label="Python script path"><button id="pyPick" class="btn" type="button">Choose script…</button></div>
        <label class="field"><span>Arguments <span class="hint">(one argument per line; spaces inside a line stay together)</span></span><textarea id="pyArgs" rows="4" spellcheck="false" placeholder="--input&#10;my file.txt"></textarea></label>
        <div class="field"><label for="pyCwd">Working directory <span class="hint">Defaults to the script’s folder</span></label><div class="row"><input id="pyCwd" class="grow" type="text" placeholder="Use script folder"><button id="pyPickCwd" class="btn" type="button">Choose folder…</button><button id="pyClearCwd" class="btn ghost" type="button">Default</button></div></div>
        <div class="row spread"><p class="hint warn">Scripts run locally with your user permissions. Run only scripts you trust.</p><button id="pyRun" class="btn primary" type="button" disabled>Run script</button></div>
      </section>
      <section id="pyResult" class="card python-result" hidden aria-live="polite"></section>
    </div>`;

  const scriptInput = $('#pyScript', root);
  const runButton = $('#pyRun', root);
  const result = $('#pyResult', root);
  $('#pyPick', root).addEventListener('click', async () => {
    const paths = await ctx.pickFiles('Choose a Python script', [['Python scripts', 'py'], ['All files', '*']], false);
    if (!paths?.[0]) return;
    scriptPath = paths[0];
    scriptInput.value = scriptPath;
    if (!$('#pyCwd', root).value) $('#pyCwd', root).placeholder = dirOf(scriptPath) || 'Use script folder';
    runButton.disabled = false;
    result.hidden = true;
  });
  $('#pyPickCwd', root).addEventListener('click', async () => {
    const path = await ctx.pickFolder('Choose the Python working directory');
    if (path) $('#pyCwd', root).value = path;
  });
  $('#pyClearCwd', root).addEventListener('click', () => { $('#pyCwd', root).value = ''; });
  runButton.addEventListener('click', () => ctx.busy(runButton, async () => {
    if (!scriptPath) return;
    result.hidden = false;
    result.innerHTML = '<div class="card-title">Running script…</div><p class="hint">Waiting for Python to finish.</p>';
    const args = $('#pyArgs', root).value.split(/\r?\n/).filter((arg) => arg.length > 0);
    try {
      const output = await ctx.call('run_python_file', {
        scriptPath,
        args,
        workingDir: $('#pyCwd', root).value.trim() || null,
      });
      const stdout = output.stdout || '(no standard output)';
      const stderr = output.stderr || '(no standard error)';
      result.innerHTML = `
        <div class="card-head"><div class="card-title">${output.success ? 'Finished successfully' : 'Script exited with an error'} <span class="badge ${output.success ? 'ok' : 'err'}">${output.exitCode == null ? 'no exit code' : `exit ${output.exitCode}`}</span></div><span class="hint">${esc(output.interpreter)} · ${esc(basename(scriptPath))}</span></div>
        <div class="python-output-grid"><div><div class="field-label">Standard output</div><pre class="log python-output">${esc(stdout)}</pre></div><div><div class="field-label">Standard error</div><pre class="log python-output">${esc(stderr)}</pre></div></div>`;
      ctx.toast(output.success ? 'Python script finished' : `Python script exited with code ${output.exitCode}`, output.success ? 'ok' : 'err');
    } catch (error) {
      result.innerHTML = `<div class="card-title">Could not run script</div><p class="hint err">${esc(typeof error === 'string' ? error : error?.message || String(error))}</p>`;
    }
  }));
  rememberTool('python');
}
