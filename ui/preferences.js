export const PREFS_KEY = 'toolbox.preferences';

export const DEFAULT_PREFS = Object.freeze({
  theme: 'system',
  accent: 'amber',
  customAccent: '#f5a524',
  density: 'comfortable',
  pins: [],
  showRecent: true,
});

export const ACCENTS = {
  amber: '#f5a524',
  blue: '#6e9fff',
  mint: '#46c6a8',
  rose: '#ef7189',
  violet: '#aa83f5',
  custom: null,
};

export function loadPrefs() {
  try {
    const saved = JSON.parse(localStorage.getItem(PREFS_KEY) || '{}');
    return {
      ...DEFAULT_PREFS,
      ...saved,
      pins: Array.isArray(saved.pins) ? saved.pins.filter((id) => typeof id === 'string') : [],
    };
  } catch {
    return { ...DEFAULT_PREFS, pins: [] };
  }
}

export function savePrefs(next) {
  const prefs = { ...DEFAULT_PREFS, ...next, pins: [...new Set(next.pins || [])] };
  try { localStorage.setItem(PREFS_KEY, JSON.stringify(prefs)); } catch { /* storage can be disabled */ }
  applyPrefs(prefs);
  window.dispatchEvent(new Event('toolbox-prefs-change'));
  return prefs;
}

export function applyPrefs(prefs = loadPrefs()) {
  const root = document.documentElement;
  root.dataset.theme = prefs.theme === 'system' ? '' : prefs.theme;
  root.dataset.density = prefs.density;
  const accent = prefs.accent === 'custom' ? prefs.customAccent : ACCENTS[prefs.accent] || ACCENTS.amber;
  root.style.setProperty('--accent', accent);
  root.style.setProperty('--accent-2', accent);
  root.style.setProperty('--accent-ink', '#17120a');
  root.style.setProperty('--accent-soft', `color-mix(in srgb, ${accent} 14%, transparent)`);
  root.style.setProperty('--accent-line', `color-mix(in srgb, ${accent} 38%, transparent)`);
}

export function togglePin(id) {
  const prefs = loadPrefs();
  const pins = prefs.pins.includes(id) ? prefs.pins.filter((x) => x !== id) : [...prefs.pins, id];
  return savePrefs({ ...prefs, pins });
}
