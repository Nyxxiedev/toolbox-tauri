import { ICON, GROUPS, TOOLS } from '../registry.js';
import { esc } from '../util.js';
import { ACCENTS, loadPrefs, savePrefs, togglePin } from '../preferences.js';

export async function renderPreferences(root, ctx) {
  const prefs = loadPrefs();
  const accent = prefs.accent === 'custom' ? prefs.customAccent : ACCENTS[prefs.accent];
  const tools = GROUPS.flatMap((group) => TOOLS.filter((tool) => tool.group === group));
  root.innerHTML = `
    <div class="page preferences-page">
      <section class="hero prefs-hero">
        <div><h2>Make Toolbox yours</h2><p>Choose a look, pin the tools you use, and shape your home screen. Your preferences stay on this device.</p></div>
      </section>
      <section class="card prefs-section">
        <div class="card-head"><div><div class="card-title">Appearance</div><p class="hint">Theme, accent colour, and spacing.</p></div></div>
        <div class="prefs-controls">
          <label class="field"><span>Theme</span><select id="prefTheme"><option value="system" ${prefs.theme === 'system' ? 'selected' : ''}>Use system setting</option><option value="dark" ${prefs.theme === 'dark' ? 'selected' : ''}>Dark</option><option value="light" ${prefs.theme === 'light' ? 'selected' : ''}>Light</option></select></label>
          <label class="field"><span>Accent colour</span><select id="prefAccent">${Object.keys(ACCENTS).map((key) => `<option value="${key}" ${prefs.accent === key ? 'selected' : ''}>${key[0].toUpperCase() + key.slice(1)}</option>`).join('')}</select></label>
          <label class="field"><span>Custom accent</span><input id="prefCustomAccent" type="color" value="${esc(prefs.customAccent)}" aria-label="Custom accent colour"></label>
          <label class="field"><span>Spacing</span><select id="prefDensity"><option value="comfortable" ${prefs.density === 'comfortable' ? 'selected' : ''}>Comfortable</option><option value="compact" ${prefs.density === 'compact' ? 'selected' : ''}>Compact</option></select></label>
        </div>
        <div class="accent-swatches" aria-label="Accent colour previews">${Object.entries(ACCENTS).filter(([key]) => key !== 'custom').map(([key, value]) => `<button type="button" class="accent-swatch${prefs.accent === key ? ' selected' : ''}" data-accent="${key}" style="--swatch:${value}" aria-label="${key} accent" title="${key}"></button>`).join('')}</div>
      </section>
      <section class="card prefs-section">
        <div class="card-head"><div><div class="card-title">Home screen</div><p class="hint">Choose what appears above your tool groups.</p></div></div>
        <div class="prefs-toggles">
          <label class="check"><input id="prefRecent" type="checkbox" ${prefs.showRecent ? 'checked' : ''}> Show recently used tools</label>
        </div>
      </section>
      <section class="card prefs-section">
        <div class="card-head"><div><div class="card-title">Pinned tools <span class="badge">${prefs.pins.length}</span></div><p class="hint">Pins appear in the sidebar and at the top of Home.</p></div></div>
        <div class="pin-picker">${tools.map((tool) => `<button type="button" class="pin-choice${prefs.pins.includes(tool.id) ? ' pinned' : ''}" data-pin="${tool.id}" aria-pressed="${prefs.pins.includes(tool.id)}">${ICON[tool.icon]}<span>${esc(tool.title)}</span><b>${prefs.pins.includes(tool.id) ? 'Pinned' : 'Pin'}</b></button>`).join('')}</div>
      </section>
      <div class="row spread"><p class="hint">Preferences are stored in this app’s local webview storage.</p><button id="resetPrefs" class="btn" type="button">Reset preferences</button></div>
    </div>`;

  const readControls = () => ({
    ...loadPrefs(),
    theme: root.querySelector('#prefTheme').value,
    accent: root.querySelector('#prefAccent').value,
    customAccent: root.querySelector('#prefCustomAccent').value,
    density: root.querySelector('#prefDensity').value,
    showRecent: root.querySelector('#prefRecent').checked,
  });
  ['#prefTheme', '#prefAccent', '#prefCustomAccent', '#prefDensity', '#prefRecent'].forEach((selector) => {
    root.querySelector(selector).addEventListener('change', () => savePrefs(readControls()));
  });
  root.querySelectorAll('[data-accent]').forEach((button) => button.addEventListener('click', () => {
    const next = readControls(); next.accent = button.dataset.accent; savePrefs(next); renderPreferences(root, ctx);
  }));
  root.querySelectorAll('[data-pin]').forEach((button) => button.addEventListener('click', () => {
    const prefs = togglePin(button.dataset.pin);
    const pinned = prefs.pins.includes(button.dataset.pin);
    button.classList.toggle('pinned', pinned);
    button.setAttribute('aria-pressed', String(pinned));
    button.querySelector('b').textContent = pinned ? 'Pinned' : 'Pin';
    root.querySelector('.prefs-section .badge').textContent = prefs.pins.length;
  }));
  root.querySelector('#resetPrefs').addEventListener('click', () => {
    savePrefs({ theme: 'system', accent: 'amber', customAccent: '#f5a524', density: 'comfortable', pins: [], showRecent: true });
    renderPreferences(root, ctx);
    ctx.toast('Preferences reset');
  });
}
