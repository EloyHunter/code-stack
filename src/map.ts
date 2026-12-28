import { escapeHtml as esc, relativeAge } from './helpers.mjs';
import { flagPath, ic, projectColors, symbol } from './icons';
import { providerName } from './model';
import type { MapLink, MapSchedule, Page, Row } from './model';
import { action, count, flagButton, noteButton } from './render';
import { activityLabel, marks, watchButton } from './map-activity';
import type { ActivityView } from './map-activity';

/** An item with a parent is a satellite: a small circle beside that parent. */
export interface MapItem { key: string; group: string; parent?: string }
export interface Circle { key: string; x: number; y: number; r: number }
export interface Cluster { group: string; x: number; y: number; width: number }
export interface MapLayout { width: number; height: number; circles: Circle[]; clusters: Cluster[] }
type Neighbours = Map<string, string[]>;

// The gap keeps the 24 px pointer targets of two satellites apart.
const GAP = 14, SATELLITE = 5, TARGET = 12, PADDING = 14, LABEL = 24, MIN_CLUSTER = 112, STEP = 6;
const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5));
const PANEL = 272, WIDE = 720, LEGEND_LIMIT = 12;
const compare = (a: string, b: string) => a < b ? -1 : a > b ? 1 : 0;

export const circleRadius = (lines: number) => Math.min(30, 8 + 4 * Math.sqrt(lines));

interface MapNode {
  row: Row; parent?: string; schedule?: MapSchedule;
  sidebarParent?: string; sidebarChildren?: string[];
}
export interface MapModel { nodes: Map<string, MapNode>; links: MapLink[] }

/** Folds the runs of a schedule into one node, and moves satellites into their parent's project. */
export function mapModel(page: Page): MapModel {
  const rows = new Map(page.results.map(row => [row.key, row])), nodes = new Map<string, MapNode>(), folded = new Map<string, string>();
  const schedules = (page.map?.schedules ?? []).filter(s => rows.has(s.parent));
  for (const s of schedules) for (const run of s.runs) folded.set(run, s.key);
  const at = (key: string) => folded.get(key) ?? key;
  for (const row of page.results) if (!folded.has(row.key)) nodes.set(row.key, {row});
  for (const s of schedules) {
    const row = {...rows.get(s.parent)!, key: s.key, title: s.name, updated: rows.get(s.runs[0])?.updated ?? 0};
    nodes.set(s.key, {row, parent: at(s.parent), schedule: s});
  }
  const links: MapLink[] = [], seen = new Set<string>();
  for (const link of [...schedules.map(s => ({parent: s.parent, child: s.key, kind: 'scheduled'})), ...page.map?.links ?? []]) {
    const parent = at(link.parent), child = at(link.child), from = nodes.get(parent), to = nodes.get(child);
    if (parent === child || !from || !to) continue;
    // A schedule has one line per conversation, however many of its runs are connected to it.
    const pair = from.schedule || to.schedule ? [parent, child].sort(compare).join(' ') : parent + ' ' + child;
    if (seen.has(pair)) continue;
    seen.add(pair);
    links.push({parent, child, kind: link.kind});
    if (link.kind === 'side') to.parent ??= parent;
    if (link.kind === 'sidebar') {
      to.sidebarParent = parent;
      (from.sidebarChildren ??= []).push(child);
    }
  }
  // A satellite can have satellites. Stop at a repeated key in case the records form a loop.
  const rootOf = (key: string) => {
    const passed = new Set<string>();
    for (let next = nodes.get(key)?.parent; next && !passed.has(key); next = nodes.get(key)?.parent) {
      passed.add(key);
      key = next;
    }
    return nodes.get(key)!.row;
  };
  for (const [key, node] of nodes) {
    if (!node.parent) continue;
    const {project, projectKey} = rootOf(key);
    node.row = {...node.row, project, projectKey};
  }
  // A Codex sidebar chat may itself coordinate many chats. Only leaf
  // conversations in the same project shrink to satellites.
  for (const node of nodes.values()) {
    if (node.sidebarParent && !node.sidebarChildren &&
        nodes.get(node.sidebarParent)?.row.projectKey === node.row.projectKey) {
      node.parent = node.sidebarParent;
    }
  }
  return {nodes, links};
}

/** Visible conversations at the other end of each conversation's lines. */
export function neighboursOf(keys: string[], links: MapLink[]): Neighbours {
  const found = new Map(keys.map(key => [key, new Set<string>()]));
  for (const {parent, child} of links) {
    if (parent === child || !found.has(parent) || !found.has(child)) continue;
    found.get(parent)!.add(child);
    found.get(child)!.add(parent);
  }
  return new Map([...found].map(([key, others]) => [key, [...others].sort(compare)]));
}

// Take the first free point on a spiral around the connected circle, or around the
// center. Every accepted point clears all earlier circles, so none can overlap.
function pack(members: MapItem[], neighbours: Neighbours, sidebarParents: Map<string,string>): Circle[] {
  const placed: Circle[] = [], waiting = new Set(members.map(item => item.key)), tried = new Map<string, number>();
  const satellites = new Map<string, string[]>(), small = new Set<string>();
  for (const {key, parent} of members) {
    if (!parent) continue;
    small.add(key);
    satellites.set(parent, [...satellites.get(parent) ?? [], key]);
  }
  type Point = {x: number; y: number};
  const place = (key: string, anchor?: Circle, preferred?: Point) => {
    const r = small.has(key) ? SATELLITE : circleRadius(neighbours.get(key)!.length), around = anchor?.key ?? '';
    const fits = (x: number, y: number) => !placed.some(c => (c.x - x) ** 2 + (c.y - y) ** 2 < (c.r + r + GAP) ** 2);
    if (preferred && fits(preferred.x,preferred.y)) return {key, r, ...preferred};
    for (let step = tried.get(around) ?? 0; ; step++) {
      const distance = STEP * Math.sqrt(step), angle = step * GOLDEN_ANGLE;
      const x = (anchor?.x ?? 0) + distance * Math.cos(angle), y = (anchor?.y ?? 0) + distance * Math.sin(angle);
      if (!fits(x,y)) continue;
      tried.set(around, step);
      return {key, x, y, r};
    }
  };
  const queue: Circle[] = [];
  // Satellites take the free points nearest their parent before anything else can.
  const add = (key: string, anchor?: Circle, preferred?: Point) => {
    if (!waiting.delete(key)) return;
    const circle = place(key, anchor, preferred);
    placed.push(circle);
    queue.push(circle);
    const children = satellites.get(key) ?? [];
    // Give a modest fan-out a single ring. Leave an opening toward the
    // chat that created this orchestrator. Crowded maps use the spiral.
    if (children.length >= 2 && children.length <= 20 && sidebarParents.has(children[0])) {
      const parent = sidebarParents.get(key);
      const origin = placed.find(c => c.key === parent);
      const gap = origin || (parent && waiting.has(parent)) ? 2 : 0;
      const step = 2 * Math.PI / (children.length + gap);
      const distance = Math.max(circle.r + SATELLITE + GAP + 10, 15 / Math.sin(step/2));
      const direction = origin ? Math.atan2(origin.y-circle.y,origin.x-circle.x) : -Math.PI/2;
      const point = (angle: number) => ({x:circle.x + distance*Math.cos(angle), y:circle.y + distance*Math.sin(angle)});
      children.forEach((child,i)=>add(child,circle,point(direction + step * (i + (gap ? 1.5 : 0)))));
      if (parent && waiting.has(parent)) add(parent,circle,point(direction));
    } else {
      for (const satellite of children) add(satellite, circle);
    }
  };
  for (const root of members) {
    add(root.key);
    for (let parent = queue.shift(); parent; parent = queue.shift()) {
      for (const key of neighbours.get(parent.key)!) add(key, parent);
    }
  }
  return placed;
}

/** Depends only on its arguments, in any order. Projects become separate clusters. */
export function mapLayout(items: MapItem[], links: MapLink[], available: number): MapLayout {
  const neighbours = neighboursOf(items.map(item => item.key), links);
  const sidebarParents = new Map(links.filter(l=>l.kind==='sidebar').map(l=>[l.child,l.parent]));
  const groups = new Map<string, MapItem[]>();
  for (const item of items) groups.set(item.group, [...groups.get(item.group) ?? [], item]);
  const blocks = [...groups].sort(([a, x], [b, y]) => y.length - x.length || compare(a, b)).map(([group, members]) => {
    members.sort((a, b) => Number(!!a.parent) - Number(!!b.parent) || neighbours.get(b.key)!.length - neighbours.get(a.key)!.length || compare(a.key, b.key));
    const circles = pack(members, neighbours, sidebarParents);
    const left = Math.min(...circles.map(c => c.x - c.r)), right = Math.max(...circles.map(c => c.x + c.r));
    const top = Math.min(...circles.map(c => c.y - c.r)), bottom = Math.max(...circles.map(c => c.y + c.r));
    const width = Math.max(MIN_CLUSTER, right - left + 2 * PADDING);
    return {group, circles, width, height: bottom - top + 2 * PADDING + LABEL,
      dx: (width - right - left) / 2, dy: LABEL + PADDING - top};
  });
  const width = Math.max(available, ...blocks.map(block => block.width));
  const layout: MapLayout = {width, height: 0, circles: [], clusters: []};
  let x = 0, y = 0, row = 0;
  for (const block of blocks) {
    if (x && x + block.width > width) { x = 0; y += row; row = 0; }
    layout.clusters.push({group: block.group, x, y, width: block.width});
    for (const c of block.circles) layout.circles.push({...c, x: c.x + block.dx + x, y: c.y + block.dy + y});
    x += block.width;
    row = Math.max(row, block.height);
  }
  layout.height = y + row;
  return layout;
}

export interface Connection { row: Row; reason: string }
const reasons: Record<string, string> = {forked: 'Forked from', side: 'Side chat of', scheduled: 'Reports to'};
export function connections(page: Page, key: string, {nodes, links} = mapModel(page)): Connection[] {
  const found: Connection[] = [];
  for (const {parent, child, kind} of links) {
    const verb = reasons[kind] ?? 'Started from';
    const row = nodes.get(child === key ? parent : child)?.row;
    if (row && child === key) found.push({row, reason: kind === 'sidebar' ? 'Created by' : verb});
    else if (row && parent === key) found.push({row, reason: kind === 'sidebar' ? 'Sidebar chat' : verb + ' this'});
  }
  return found;
}

const titleOf = (row: Row) => row.title || 'Untitled thread';
const projectOf = (row: Row) => row.project || 'Unfiled';
const px = (value: number) => String(Math.round(value * 10) / 10);
function sidebarLabel(node: MapNode) {
  const n = node.sidebarChildren?.length ?? 0;
  if (n) return (n > 1 ? 'Orchestrator · ' : '') + count(n,'sidebar chat');
  return node.sidebarParent ? 'Sidebar chat' : '';
}
function describe(page: Page, model: MapModel, node: MapNode, faded: boolean) {
  const {row} = node, related = connections(page, row.key, model);
  const role = sidebarLabel(node) || (node.schedule ? 'scheduled task with ' + count(node.schedule.count, 'run') : node.parent ? 'side chat' : '');
  return [titleOf(row), role, projectOf(row), providerName(row.provider), faded ? 'outside the range' : '',
    count(related.length, 'connection'), ...related.slice(0, 3).map(c => c.reason + ': ' + titleOf(c.row))].filter(Boolean).join(', ');
}

export function mapView(page: Page, width: number, options: ActivityView = {}) {
  if (!page.results.length) return '';
  const beside = width >= WIDE, model = mapModel(page), {nodes, links} = model, faded = new Set(page.map?.faded);
  const all = [...nodes.values()];
  const layout = mapLayout(all.map(({row, parent}) => ({key: row.key, group: row.projectKey, parent})), links, Math.max(240, beside ? width - PANEL : width));
  const names = new Map(all.map(({row}) => [row.projectKey, projectOf(row)]));
  const colors = projectColors([...names.keys()]), at = new Map(layout.circles.map(c => [c.key, c]));
  const inRange = page.results.length - faded.size + all.reduce((sum, {schedule: s}) => sum + (s ? s.count - s.runs.length : 0), 0);
  const lines = links.map(({parent, child}) => {
    const a = at.get(parent), b = at.get(child);
    return a && b ? '<line data-parent="' + esc(parent) + '" data-child="' + esc(child) + '" x1="' + px(a.x) + '" y1="' + px(a.y) + '" x2="' + px(b.x) + '" y2="' + px(b.y) + '"/>' : '';
  }).join('');
  // HTML siblings keep keyboard stops and focus rings independent of the SVG.
  const labels = layout.clusters.map(c => {
    const name = names.get(c.group) ?? '';
    return '<div class="map-project" style="left:' + 100*c.x/layout.width + '%;top:' + 100*c.y/layout.height +
      '%;width:' + 100*c.width/layout.width + '%"><span class="ell" title="' + esc(name) + '">' +
      esc(name) + '</span>' + noteButton(c.group,name,'map',page) + '</div>';
  }).join('');
  const circles = layout.circles.map((c, index) => {
    const node = nodes.get(c.key)!, {row, schedule} = node, small = !!node.parent, old = faded.has(c.key), position = ' cx="' + px(c.x) + '" cy="' + px(c.y) + '"';
    const sidebarCount = node.sidebarChildren?.length ?? 0;
    const context = [projectOf(row),providerName(row.provider),sidebarLabel(node)].filter(Boolean).join(' · ');
    const activityKey = schedule ? schedule.runs[0] ?? '' : row.key;
    const item = options.activity?.[activityKey], prefix = schedule ? 'Latest run · ' : '';
    // A schedule has no thread of its own. Represent only its flagged, listed runs.
    const flagged = (schedule?.runs ?? [row.key]).filter(key => options.flags?.[key] !== undefined);
    const comment = flagged.length > 1 ? count(flagged.length,'flagged run') : options.flags?.[flagged[0]];
    const badge = flagged.length ? '<g class="map-flag-mark" aria-hidden="true"' +
      (flagged.length > 1 ? action('run-flags',row.key) : action('edit-flag',flagged[0])) +
      ' transform="translate(' + px(c.x + Math.max(8,c.r * .8)) + ' ' + px(c.y + c.r * .65) + ')">' +
      '<circle r="7.5"/><g transform="scale(.6) translate(-12 -12)">' + flagPath + '</g></g>' : '';
    return '<g class="map-node' + (small ? ' small' : '') + (old ? ' faded' : '') + '" role="button" tabindex="' + (index ? -1 : 0) + '" aria-pressed="false"' +
      (node.sidebarParent ? ' data-sidebar-parent="' + esc(node.sidebarParent) + '"' : '') +
      (flagged.length ? ' data-flag-comment="' + esc(comment) + '"' : '') +
      action('map-node', c.key) + ' data-map-title="' + esc(titleOf(row)) + '" data-activity-key="' + esc(activityKey) + '" data-status-prefix="' + prefix +
      '" data-map-context="' + esc(context) + '" data-map-status="' + prefix + activityLabel(item) + '" aria-label="' + esc(describe(page, model, node, old)) + (flagged.length ? ', flagged' : '') + '">' +
      (small ? '<circle class="map-hit"' + position + ' r="' + TARGET + '"/>' : '') +
      '<circle class="map-ring"' + position + ' r="' + px(c.r + (small ? 3 : 4.5)) + '"/>' +
      '<circle class="map-dot"' + position + ' r="' + px(c.r) + '" fill="' + colors.get(row.projectKey) + '"/>' +
      (sidebarCount ? '<text class="map-sidebar-count" x="' + px(c.x) + '" y="' + px(c.y) + '" text-anchor="middle" dominant-baseline="central">' + sidebarCount + '</text>' : '') +
      (schedule ? '<text class="map-count" x="' + px(c.x) + '" y="' + px(c.y + c.r + 11) + '" text-anchor="middle">' + (schedule.count > 999 ? '999+' : schedule.count) + '</text>' : '') +
      '<g class="map-marks" aria-hidden="true" transform="translate(' + px(c.x) + ' ' + px(c.y) + ')" data-radius="' + px(c.r) + '">' +
      marks(item, c.r, options.now ?? Date.now()) + '</g>' + badge + '</g>';
  }).join('');
  const legend = layout.clusters.slice(0, LEGEND_LIMIT).map(c => '<li><i style="background:' + colors.get(c.group) + '"></i><span class="ell">' + esc(names.get(c.group)) + '</span></li>').join('') +
    (layout.clusters.length > LEGEND_LIMIT ? '<li>' + count(layout.clusters.length - LEGEND_LIMIT, 'more project') + '</li>' : '') +
    (all.some(node => node.sidebarChildren) ? '<li><i class="small"></i>Sidebar chats</li>' : '') +
    (all.some(node => node.parent && !node.sidebarParent) ? '<li><i class="small"></i>Side chats and scheduled runs</li>' : '') +
    (faded.size ? '<li><i class="old"></i>Outside the range</li>' : '');
  const omitted = page.map?.omittedConnected ?? 0;
  const notice = [page.total > inRange ? 'Showing ' + inRange.toLocaleString() + ' of ' + count(page.total, 'conversation') + ', most recent first. Choose a shorter range or filter by app or project.' : '',
    omitted ? count(omitted, 'more connected conversation') + ' not shown.' : ''].filter(Boolean).join(' ');
  const summary = 'Map of ' + count(inRange, 'conversation') + ' in ' + count(layout.clusters.length, 'project') + ' with ' + count(links.length, 'connection') +
    '. Use the arrow keys to move between conversations and Return to open one.';
  return '<div class="map' + (beside ? ' beside' : '') + '"><ul class="map-legend" aria-label="Map legend">' + legend +
    '<li><i class="working"></i>Working</li><li><b class="finished">✓</b>Finished in last 10 min</li><li><i class="unread"></i>Unread</li></ul>' +
    (notice ? '<p class="map-notice">' + esc(notice) + '</p>' : '') +
    '<div class="map-body"><div class="map-scene"><svg class="map-canvas" role="group" aria-label="' + esc(summary) + '" viewBox="0 0 ' + px(layout.width) + ' ' + px(layout.height) +
    '" style="max-width:' + px(layout.width) + 'px;aspect-ratio:' + px(layout.width) + '/' + px(layout.height) + '">' +
    '<g class="map-lines" aria-hidden="true">' + lines + '</g>' + circles + '</svg>' + labels + '</div>' +
    '<section class="map-details" aria-label="Conversation details"></section></div></div>' +
    '<div id="map-tip" role="tooltip" hidden></div>';
}

function mapOverview({nodes}: MapModel, faded: Set<string>) {
  const hint = '<p>Select a circle to see its connections. Larger circles have more connections.</p>';
  const chats = [...nodes.values()].filter(node => node.sidebarParent && !node.schedule)
    .map(node => node.row).sort((a,b) => Number(faded.has(a.key)) - Number(faded.has(b.key)) ||
      b.updated - a.updated || compare(a.key,b.key));
  if (!chats.length) return hint;
  const list = chats.map(row => '<li><button' + action('map-node',row.key) + ' data-origin="sidebar">' +
    '<span class="map-sidebar-label"><span>' + esc(titleOf(row)) + '</span><span class="map-reason">' +
    esc(projectOf(row)) + (faded.has(row.key) ? ' · Outside the range' : '') + '</span></span></button></li>').join('');
  return hint + '<h3>' + count(chats.length,'sidebar chat') + '</h3><ul class="map-sidebar-list">' + list + '</ul>';
}

export function mapDetails(page: Page, key: string, options: ActivityView = {}) {
  const model = mapModel(page), node = model.nodes.get(key);
  if (!node) return mapOverview(model, new Set(page.map?.faded));
  const {row, schedule} = node, related = connections(page, key, model);
  const rows = new Map(page.results.map(item => [item.key, item]));
  const status = (id: string) => '<span data-activity-label="' + esc(id) + '">' + activityLabel(options.activity?.[id]) + '</span>';
  const chat = (target: Row, run = false) => '<button class="ctl map-chat"' + action('map-chat',target.key) +
    ' aria-controls="agent-panel" aria-label="Start new chat about ' + esc(titleOf(target)) +
    (run && target.updated ? ', ' + esc(new Date(target.updated).toLocaleString()) : '') + '">' +
    ic('agent') + (run ? 'Chat' : 'Start new chat') + '</button>';
  const runs = (schedule?.runs ?? []).map(run => rows.get(run)!).map(run => '<li class="map-run"><button' + action('open', run.key) + ' title="Open in ' + providerName(run.provider) + '"><span class="map-reason">' +
    relativeAge(run.updated) + ' · ' + status(run.key) + '</span><span class="ell">' + esc(titleOf(run)) + '</span></button>' +
    '<div class="map-run-actions">' + watchButton(run.key,titleOf(run),options,true) + chat(run,true) +
    flagButton(run,options.flags?.[run.key],'map') + '</div></li>').join('');
  const children = (node.sidebarChildren ?? []).map(k=>model.nodes.get(k)!.row).sort((a,b)=>b.updated-a.updated);
  const sidebar = children.map(child=>'<li><button' + action('map-node',child.key) + ' title="' + esc(titleOf(child)) + '"><span class="ell">' + esc(titleOf(child)) + '</span></button></li>').join('');
  const others = related.filter(c=>!node.sidebarChildren?.includes(c.row.key));
  const list = others.map(c => '<li><button' + action('map-node', c.row.key) + '><span class="map-reason">' + c.reason + '</span><span class="ell">' + esc(titleOf(c.row)) + '</span></button></li>').join('');
  const heading = node.sidebarParent && others.length===1 ? '' : '<h3>' + count(others.length,'connection') + '</h3>';
  return '<div class="map-heading"><h2>' + esc(titleOf(row)) + '</h2>' + (schedule ? '' : flagButton(row,options.flags?.[key],'map')) +
    '</div><p class="map-meta">' + symbol(row.provider) + '<span>' + esc([projectOf(row), providerName(row.provider), schedule ? 'Scheduled task' : relativeAge(row.updated)].join(' · ')) + '</span></p>' +
    (page.map?.faded.includes(key) ? '<p>No recorded activity in this range.</p>' : '') +
    (schedule ? '' : '<p>' + (children.length > 1 ? '<strong class="map-coordinator">Orchestrator</strong> · ' : '') +
      status(key) + '</p><div class="map-actions"><button class="ctl solid"' + action('open', key) + '>Open in ' + providerName(row.provider) + ic('arrow') + '</button>' +
      watchButton(key,titleOf(row),options) + chat(row) + '</div>') +
    (list ? heading + '<ul>' + list + '</ul>' : !sidebar ? '<p>No recorded connections.</p>' : '') +
    (sidebar ? '<h3>' + count(children.length,'sidebar chat') + '</h3><ul class="map-sidebar-list">' + sidebar + '</ul>' : '') +
    (schedule ? '<h3>' + count(schedule.count, 'run') + '</h3>' + (schedule.count > schedule.runs.length ? '<p>Showing the latest ' + schedule.runs.length + '.</p>' : '') + '<ul>' + runs + '</ul>' : '');
}

/** Shows the selection without redrawing the circles, which keeps keyboard focus. */
export function markMap(container: HTMLElement, page: Page, key: string, options: ActivityView = {}) {
  const nodes = Array.from(container.querySelectorAll<SVGElement>('.map-node'));
  const current = nodes.find(node => node.dataset.key === key);
  const found = !!current;
  const changed = current ? !current.classList.contains('selected') : nodes.some(node => node.classList.contains('selected'));
  for (const node of nodes) {
    const selected = node.dataset.key === key;
    node.classList.toggle('selected', selected);
    node.classList.toggle('sidebar-related', found && (node.dataset.sidebarParent === key || node.dataset.key === current?.dataset.sidebarParent));
    node.setAttribute('aria-pressed', String(selected));
    // Without a selection the last tab stop stays where it was.
    if (found) node.setAttribute('tabindex', selected ? '0' : '-1');
  }
  for (const line of container.querySelectorAll<SVGElement>('.map-lines line')) {
    line.classList.toggle('on', found && (line.dataset.parent === key || line.dataset.child === key));
  }
  const details = container.querySelector('.map-details');
  // The overview only changes when the map is redrawn or a selection clears.
  // Keep the focused button in place on Escape with no visible selection.
  if (details && (found || changed || !details.hasChildNodes())) {
    details.innerHTML = mapDetails(page, key, options);
    if (changed) details.scrollTop = 0;
  }
}
