import { escapeHtml as esc } from './helpers.mjs';
import { ic } from './icons';
import type { Page, ThreadFlags } from './model';
import { action } from './render';

export interface Activity {
  state: 'working' | 'finished' | 'stopped' | 'waiting' | 'unknown';
  finishedAt: number | null;
  unread: boolean | null;
  inferred: boolean;
  unreadInferred?: boolean;
}
export interface Watch { key: string; title: string }
export interface ActivityView { activity?: Record<string, Activity>; watches?: Watch[]; now?: number; flags?: ThreadFlags }
export const finishWindow = 600_000;

export function activityKeys(page: Page, watches: Watch[]) {
  const visible = new Set(page.results.map(r => r.key));
  const schedules = page.map?.schedules.filter(s => visible.has(s.parent)) ?? [];
  const grouped = new Set(schedules.flatMap(s => s.runs));
  const individual = page.results.filter(row => !grouped.has(row.key));
  const latest = schedules.map(s => s.runs[0]);
  const keys = [...watches.map(w => w.key), ...individual.map(r => r.key), ...latest, ...page.results.map(r => r.key)];
  return [...new Set(keys.filter(key => /^[a-f0-9]{64}$/.test(key)))].slice(0,1024);
}

const names = { working:'Working', finished:'Finished', stopped:'Stopped', waiting:'Waiting', unknown:'Status unavailable' };
function stateLabel(item?: Activity) {
  const state = item ? names[item.state] : names.unknown;
  const estimate = item?.inferred && item.state !== 'unknown' ? ' (estimated)' : '';
  return state + estimate;
}

export function activityLabel(item?: Activity) {
  return stateLabel(item) + (item?.unread ? item.unreadInferred ? ' · Possibly unread' : ' · Unread' : '');
}

function recentFinish(item: Activity, now: number) {
  const age = item.finishedAt === null ? Infinity : now - item.finishedAt;
  return item.state === 'finished' && !item.inferred && age >= 0 && age < finishWindow;
}

export function threadIndicators(item: Activity | undefined, now: number) {
  const read = item?.unread == null ? '' : item.unread ? 'unread' : 'seen';
  const receipt = !read ? 'Read status unavailable' : item?.unreadInferred ? 'Possibly ' + read : read === 'seen' ? 'Seen' : 'Unread';
  const state = !item || item.state === 'unknown' || (item.state === 'finished' && !recentFinish(item,now)) ? '' : item.state;
  const icon = state === 'working' ? '<i></i>' : state ? ic({finished:'check',waiting:'clock',stopped:'stop'}[state]) : '';
  const badge = state ? icon + '<span>' + (state === 'working' && item?.inferred ? 'Likely busy' : names[state]) + '</span>' : '';
  return {read, receipt, state, badge, status:stateLabel(item)};
}

/** Change only the two markers. Keep the open button, focus and destination intact. */
export function updateThreadActivity(row: HTMLButtonElement, item: Activity | undefined, now: number) {
  const {read, receipt, state, badge, status} = threadIndicators(item,now);
  const dot = row.querySelector<HTMLElement>('.thread-read')!;
  const signal = row.querySelector<HTMLElement>('.thread-state')!;
  if (dot.title === receipt && signal.title === status && signal.dataset.state === state) return;
  dot.dataset.read = read;
  dot.classList.toggle('estimated',!!item?.unreadInferred);
  dot.title = receipt;
  signal.dataset.state = state;
  signal.title = status;
  signal.innerHTML = badge;
  row.setAttribute('aria-label',row.title + ' · ' + status + ' · ' + receipt);
}

export function marks(item: Activity | undefined, r: number, now: number) {
  if (!item) return '';
  const finish = recentFinish(item,now);
  const ring = item.state === 'working' ? '<circle class="map-working" r="' + (r+6) + '"/>' : '';
  const check = finish ? '<g class="map-finish"><circle r="5" cx="' + r + '" cy="' + (-r) + '"/><path transform="translate(' + r + ' ' + (-r) + ')" d="m-2.6 0 1.7 1.7 3.5-3.6"/></g>' : '';
  const unread = item.unread ? '<circle class="map-unread" cx="' + (-r) + '" cy="' + (-r) + '" r="3.5"/>' : '';
  return ring + check + unread;
}

export function watchButton(key: string, title: string, options: ActivityView, run = false) {
  const watched = options.watches?.some(w => w.key === key);
  return '<button class="ctl map-watch-button"' + action(watched ? 'map-unwatch' : 'map-watch', key) +
    ' aria-label="' + (watched ? 'Stop watching ' : 'Watch ') + esc(title) + '">' +
    (watched ? 'Unwatch' : 'Watch') + (run ? ' run' : '') + '</button>';
}

export function watchStrip(options: ActivityView, destination: (key:string)=>string|undefined = ()=>undefined) {
  if (!options.watches?.length) return '';
  const items = options.watches.map(w => {
    const key=destination(w.key), item=options.activity?.[w.key];
    const title=key ? '<button class="watch-title"'+action('map-locate',key)+'>'+esc(w.title)+'</button>' : '<span>'+esc(w.title)+'</span>';
    return '<li>'+title+'<small data-activity-label="' + esc(w.key) + '" data-working="'+(item?.state==='working')+'" data-unread="'+!!item?.unread+'">' +
      activityLabel(item) + '</small><button class="ctl"' + action('map-unwatch',w.key) +
      ' aria-label="Stop watching ' + esc(w.title) + '">Remove</button></li>';
  }).join('');
  return '<section class="map-watches" aria-label="Watched conversations"><h2>Watching</h2><ul>' + items + '</ul></section>';
}

export function updateActivity(container: HTMLElement, options: ActivityView) {
  const now = options.now ?? Date.now();
  for (const node of container.querySelectorAll<SVGElement>('.map-node')) {
    const item = options.activity?.[node.dataset.activityKey ?? ''];
    const status = (node.dataset.statusPrefix ?? '') + activityLabel(item);
    if (node.dataset.mapStatus !== status) node.dataset.mapStatus = status;
    const layer = node.querySelector<SVGGElement>('.map-marks');
    if (!layer) continue;
    const html = marks(item,Number(layer.dataset.radius),now);
    if (layer.dataset.rendered !== html) {
      layer.innerHTML = html;
      layer.dataset.rendered = html;
    }
  }
  for (const label of container.querySelectorAll<HTMLElement>('[data-activity-label]')) {
    const item=options.activity?.[label.dataset.activityLabel ?? ''];
    const value = activityLabel(item);
    label.dataset.working=String(item?.state==='working');
    label.dataset.unread=String(!!item?.unread);
    if (label.textContent !== value) label.textContent = value;
  }
}

/** Pointer placement uses event coordinates. Keyboard placement reads the focused circle once. */
export function mapTooltips(container: HTMLElement) {
  type Owner = SVGElement | HTMLButtonElement;
  let owner: Owner | null = null;
  const tip = () => container.querySelector<HTMLElement>('[role="tooltip"]');
  function hide() {
    const box = tip();
    if (box) box.hidden = true;
    owner?.removeAttribute('aria-describedby');
    owner = null;
  }
  function sync() {
    if (!owner?.isConnected) { hide(); return; }
    const box = tip();
    if (!box) return;
    const {mapTitle, mapContext, mapStatus, flagComment} = owner.dataset;
    box.textContent = [mapTitle,mapContext,mapStatus].filter(Boolean).join('\n');
    if (flagComment !== undefined) {
      const flag = document.createElement('div');
      flag.className = mapTitle ? 'tip-flag with-details' : 'tip-flag';
      flag.innerHTML = ic('flag') + '<span>' + esc(flagComment || 'Flagged') + '</span>';
      box.prepend(flag);
    }
  }
  const nodeAt = (target: EventTarget | null) => target instanceof Element ? target.closest<Owner>('.map-node,.flag-button.flagged') : null;
  function show(node: Owner, x: number, y: number) {
    hide();
    const box = tip();
    if (!box) return;
    owner = node;
    sync();
    box.style.left = Math.max(8,Math.min(x+12,innerWidth-Math.min(300,innerWidth-16)-8)) + 'px';
    box.style.top = (y > innerHeight/2 ? y-12 : y+16) + 'px';
    box.style.transform = y > innerHeight/2 ? 'translateY(-100%)' : '';
    box.hidden = false;
    node.setAttribute('aria-describedby',box.id);
  }
  container.addEventListener('pointerover',e => {
    const node = nodeAt(e.target);
    if (node && node !== owner && !document.querySelector('dialog[open],#menu:not([hidden])')) show(node,e.clientX,e.clientY);
  });
  container.addEventListener('pointerout',e => {
    if (owner && nodeAt(e.relatedTarget) !== owner) hide();
  });
  container.addEventListener('focusin',e => {
    const node = nodeAt(e.target);
    if (!node) return;
    const rect = node.getBoundingClientRect();
    show(node,rect.left+rect.width/2,rect.bottom);
  });
  container.addEventListener('focusout',hide);
  container.addEventListener('keydown',e => { if (e.key === 'Escape') hide(); });
  window.addEventListener('scroll',hide,true);
  window.addEventListener('blur',hide);
  return {sync,hide};
}
