// Home dashboard: greeting, quick stats, recently used and every tool by group.

import { ICON, GROUPS, TOOLS } from '../registry.js';
import { esc } from '../util.js';
import { loadPrefs, togglePin } from '../preferences.js';

const RECENT_KEY = 'toolbox.recent';

function recentIds() {
  try {
    return JSON.parse(localStorage.getItem(RECENT_KEY) || '[]').filter((id) => TOOLS.some((t) => t.id === id));
  } catch {
    return [];
  }
}

export function rememberTool(id) {
  try {
    const next = [id, ...recentIds().filter((x) => x !== id)].slice(0, 5);
    localStorage.setItem(RECENT_KEY, JSON.stringify(next));
  } catch {
    /* storage may be unavailable; harmless */
  }
}

function card(tool, recent = false) {
  const pinned = loadPrefs().pins.includes(tool.id);
  return `
    <div class="tool-card tint-${tool.tint}" data-tool="${tool.id}" role="link" tabindex="0" title="${esc(tool.sub)}" aria-label="Open ${esc(tool.title)}">
      ${recent ? '<span class="rec">Recent</span>' : ''}
      <span class="card-actions"><button class="pin-tool${pinned ? ' is-pinned' : ''}" data-pin="${tool.id}" type="button" title="${pinned ? 'Unpin tool' : 'Pin tool'}" aria-label="${pinned ? 'Unpin' : 'Pin'} ${esc(tool.title)}" aria-pressed="${pinned}">${pinned ? '★' : '☆'}</button></span>
      <span class="icon-tile">${ICON[tool.icon]}</span>
      <span>
        <h3>${esc(tool.title)}</h3>
        <p>${esc(tool.sub)}</p>
      </span>
    </div>`;
}

function bindToolCards(container, ctx) {
  container.querySelectorAll('.tool-card').forEach((el) => {
    el.addEventListener('click', (event) => {
      if (event.target.closest('[data-pin]')) return;
      ctx.go(el.dataset.tool);
    });
    el.addEventListener('keydown', (event) => {
      if ((event.key === 'Enter' || event.key === ' ') && !event.target.closest('[data-pin]')) {
        event.preventDefault(); ctx.go(el.dataset.tool);
      }
    });
  });
}

function updatePinButtons(root, id) {
  const pinned = loadPrefs().pins.includes(id);
  root.querySelectorAll(`[data-pin="${id}"]`).forEach((button) => {
    button.classList.toggle('is-pinned', pinned);
    button.classList.toggle('pinned', pinned);
    button.setAttribute('aria-pressed', String(pinned));
    if (button.classList.contains('pin-tool')) {
      button.textContent = pinned ? '★' : '☆';
      button.title = pinned ? 'Unpin tool' : 'Pin tool';
      const name = button.closest('.tool-card')?.querySelector('h3')?.textContent || '';
      button.setAttribute('aria-label', `${pinned ? 'Unpin' : 'Pin'} ${name}`);
    } else {
      button.querySelector('b').textContent = pinned ? 'Pinned' : 'Pin';
    }
  });
}

function updatePinnedHome(root, ctx) {
  const area = root.querySelector('#homePinned');
  if (!area) return;
  const pinnedTools = loadPrefs().pins.map((id) => TOOLS.find((tool) => tool.id === id)).filter(Boolean);
  area.innerHTML = pinnedTools.length
    ? `<div class="section-title">Pinned</div><div class="tool-grid">${pinnedTools.map((tool) => card(tool)).join('')}</div>`
    : '';
  bindToolCards(area, ctx);
}

export async function renderHome(root, ctx) {
  const prefs = loadPrefs();
  const recent = recentIds();
  const recentTools = recent.map((id) => TOOLS.find((t) => t.id === id)).filter(Boolean);
  root.innerHTML = `
    <div class="page">
      <div id="homePinned"></div>
      ${prefs.showRecent && recentTools.length ? `<div class="section-title">Recently used</div><div class="tool-grid" id="recentGrid">${recentTools.map((t) => card(t, true)).join('')}</div>` : ''}

      ${GROUPS.map((group) => {
        const tools = TOOLS.filter((t) => t.group === group);
        return `
          <div class="section-title">${esc(group)}</div>
          <div class="tool-grid">${tools.map((t) => card(t)).join('')}</div>`;
      }).join('')}

      <p class="hint" style="margin-top:6px">* Network access is only used by YouTube downloads and the Speed Test. Press <kbd class="kbd">Ctrl K</kbd> anywhere to jump to a tool.</p>
    </div>`;

  bindToolCards(root, ctx);
  updatePinnedHome(root, ctx);
  root.querySelector('.page').addEventListener('click', (event) => {
    const button = event.target.closest('[data-pin]');
    if (!button) return;
    event.stopPropagation();
    togglePin(button.dataset.pin);
    updatePinButtons(root, button.dataset.pin);
    updatePinnedHome(root, ctx);
  });
}
