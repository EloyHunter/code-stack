import { escapeHtml as esc, highlight, relativeAge } from './helpers.mjs';
import { ic, logo, symbol, tile } from './icons';
import { daysName, modeNames, providerName } from './model';
import type { BrowseLayout, MapRange, Mode, Page, Prefs, Project, Row, Rule, ThreadFlags } from './model';

export const attr = (label: string) => ' aria-label="' + esc(label) + '" title="' + esc(label) + '"';
export const action = (name: string, key = '') => ' data-action="' + esc(name) + '" data-key="' + esc(key) + '"';
export const count = (n: number, noun: string) => n.toLocaleString() + ' ' + noun + (n === 1 ? '' : 's');
export const mac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
const icons: Record<Mode, string> = {browse:'grid',recent:'clock',pinned:'pin',archive:'archive',hidden:'folder'};
const viewIcons: Record<string,string> = Object.assign(Object.create(null), {Today:'sun','Release work':'rocket',Design:'shapes',Research:'flask'});
export function sidebar(p: Prefs, rule: Rule, page: Page, selected: number, busy: boolean, desk = false) {
  const layouts = [['desk','desk','Desk'],['projects','folder','Projects'],['threads','threads','Threads'],['map','map','Map']];
  const workspace = layouts.map(([key, icon, label]) => {
    const current = selected < 0 && rule.mode==='browse' && key===(desk?'desk':p.browseLayout);
    return '<button class="nav '+(current?'active':'')+'"'+action('layout',key)+(current?' aria-current="page"':'')+'>'+ic(icon)+label+'</button>';
  }).join('');
  const modes: Mode[] = ['recent','pinned','archive'];
  if (p.org.hidden.length || rule.mode === 'hidden') modes.push('hidden');
  const nav = modes.map(mode => {
    const current = selected < 0 && mode === rule.mode;
    return '<button class="nav '+ (current?'active':'') +'"'+action('navigate',mode)+(current?' aria-current="page"':'')+'>'+ic(icons[mode])+modeNames[mode]+'</button>';
  }).join('');
  const views = p.views.map((v,i) => '<div class="saved-item"><button class="nav '+(i===selected?'active':'')+'"'+action('view',String(i))+'><span class="view-icon v-'+(viewIcons[v.name]||'bookmark')+'">'+ic(viewIcons[v.name]||'bookmark')+'</span><span class="ell">'+esc(v.name)+'</span></button><button class="square delete-view"'+action('delete-view',String(i))+attr('Remove saved view '+v.name)+'>'+ic('x')+'</button></div>').join('');
  const warn = page.sources.some(s=>s.state==='stale'||s.state==='unavailable');
  const ready = page.sources.filter(s=>s.state==='ready').length;
  const label = busy?'Refreshing…':warn?'Source status':ready?'Local workspace':'Index status';
  return '<div class="brand">'+logo+'Code Stack<button class="square"'+action('sidebar')+attr('Hide sidebar')+'>'+ic('sidebar')+'</button></div><nav aria-label="Workspace">'+workspace+'</nav><hr><div class="sidelabel">Library</div><nav aria-label="Library">'+nav+'</nav><hr><div class="sidelabel flex">Saved views<button class="square spacer"'+action('save')+attr('Save current view')+'>'+ic('plus')+'</button></div><nav aria-label="Saved views">'+views+'</nav><div class="last"><button class="nav"'+action('launch')+'>'+ic('bolt')+'Quick Launch<span class="flex"><kbd>'+(mac?'⌥':'Alt')+'</kbd><kbd>Space</kbd></span></button><button class="nav"'+action('appearance')+'>'+ic('sliders')+'Appearance</button><hr><div class="stamp flex"><button class="status-button"'+action('sources')+attr('Source status and refresh')+'><i class="indicator '+(busy?'wait':warn?'warn':'')+'"></i>'+label+'</button><button class="square"'+action('theme')+attr('Switch color mode')+'>'+ic(p.night?'sun':'moon')+'</button></div></div>';
}
export const hasFilter = (r: Rule) => !!(r.provider!=='all'||r.project||r.days||r.tag||r.section||r.byApp);
// With an empty query, search returns every visible thread, ordered before pagination.
export function dashboardMode(r: Rule, layout: BrowseLayout = 'projects') {
  if (r.mode !== 'browse') return r.mode;
  return r.text.trim() || layout === 'threads' ? 'search' : layout === 'map' ? 'map' : r.mode;
}
export const isMap = (r: Rule, layout: BrowseLayout) => dashboardMode(r, layout) === 'map';
export function isFlat(r: Rule, layout: BrowseLayout = 'projects') {
  const mode = dashboardMode(r, layout);
  return !!r.text.trim() || mode === 'search' || mode === 'archive' || mode === 'recent';
}
export function layoutSwitch(layout: BrowseLayout, legendOnly=false) {
  const button = (value: BrowseLayout, icon: string, label: string, hint: string) =>
    '<button type="button"' + action('layout', value) + ' aria-pressed="' + (layout === value) +
    '" aria-controls="rows" title="' + hint + '">' + ic(icon) + label + '</button>';
  const legend = layout === 'threads' ? '<span class="read-legend" title="A dashed outline indicates an estimate. Blank means no read status.">' +
    '<i class="thread-read" data-read="unread"></i>Unread<i class="thread-read" data-read="seen"></i>Seen</span>' : '';
  if(legendOnly)return legend;
  return '<span class="layout-switch" role="group" aria-label="Browse layout">' +
    button('projects', 'folder', 'Projects', 'Group threads by project') +
    button('threads', 'list', 'Threads', 'Show all threads in one list') +
    button('map', 'map', 'Map', 'Show recent activity and connections') + '</span>' + legend;
}
export const rangeNames: Record<MapRange,string> = {today:'Today', yesterday:'Yesterday', '3days':'3 days', week:'Week', month:'Month'};
export function rangeSwitch(range: MapRange) {
  return '<span class="layout-switch range-switch" role="group" aria-label="Activity range">' +
    Object.entries(rangeNames).map(([key, label]) => '<button type="button"' + action('range', key) +
      ' aria-pressed="' + (key === range) + '" aria-controls="rows">' + label + '</button>').join('') + '</span>';
}
export const sortName = (r: Rule) => r.sort==='name'?'Name':r.sort==='activity'?'Last activity':r.text.trim()?'Relevance':r.mode==='recent'?'Last opened':'Last activity';
export function sortOptions(r: Rule) {
  const values: Rule['sort'][] = r.text.trim() || r.mode === 'recent' ? ['relevance', 'activity', 'name'] : ['activity', 'name'];
  return values.map(value => {
    const name = sortName({...r, sort: value});
    return {name, key: 'order', value, selected: name === sortName(r)};
  });
}
export function toolbar(r: Rule, sortable = true) {
  const tabs = ['all','codex','claude'].map(app => '<button '+action('provider',app)+' aria-pressed="'+(r.provider===app)+'" class="'+(r.provider===app?'on':'')+'">'+(app==='all'?'':symbol(app))+providerName(app)+'</button>').join('');
  return '<div class="tabs" aria-label="Filter by app">'+tabs+'</div><div class="controls">'+(sortable?'<button class="ctl ghost sort"'+action('sort')+attr('Sort by '+sortName(r))+'>'+ic('sort')+'<span>'+sortName(r)+'</span>'+ic('down','caret')+'</button>':'')+'<button class="ctl filters '+(hasFilter(r)?'on':'')+'"'+action('filters')+attr('Filters')+'>'+ic('filter')+'<span>Filters</span></button>'+(r.text||hasFilter(r)?'<button class="ctl"'+action('save')+attr('Save view')+'>'+ic('bookmark')+'<span class="extra">Save view</span></button>':'')+'</div>';
}
export function chips(r: Rule, page: Page) {
  const chip = (key: string, name: string, icon: string) => '<button class="chip"'+action('remove',key)+attr('Remove '+name)+'>'+ic(icon)+esc(name)+ic('x')+'</button>';
  return [r.days?chip('days',daysName(r.days),'calendar'):'', r.project?chip('project',page.choices.find(c=>c.key===r.project)?.name||'Project','folder'):'',
    r.section?chip('section',r.section,'list'):'',r.tag?chip('tag',r.tag,'bookmark'):'',r.byApp?chip('byApp','By app','layers'):'',r.provider!=='all'?chip('provider',providerName(r.provider),'boltbox'):''].join('') +
    (hasFilter(r)?'<button class="text"'+action('reset')+'>Clear filters</button>':'');
}
export function flagButton(row: Row, comment: string | undefined, style: 'row' | 'map') {
  const flagged = comment !== undefined;
  if (!flagged && style === 'row') return '';
  const label = (flagged ? 'Edit flag for ' : 'Add flag to ') + (row.title || 'Untitled thread');
  return '<button class="flag-button ' + style + '-flag' + (flagged ? ' flagged' : '') + '"' +
    action('edit-flag',row.key) + ' aria-label="' + esc(label) + '" aria-haspopup="dialog"' +
    (flagged ? ' data-flag-comment="' + esc(comment) + '"' : ' title="Add flag"') + '>' + ic('flag') + '</button>';
}
export function noteButton(key: string, name: string, origin: string, page?: Page) {
  const token = page?.notes?.[key], enabled = !!key && (!page?.notes || !!token);
  const saved = token && page?.noted.includes(token);
  return '<button type="button" class="project-note-button' + (saved ? ' saved' : '') + '"' +
    action('project-note', key) + ' data-origin="' + esc(origin) + '" data-project="' + esc(name) + '"' +
    attr(enabled ? 'Open project note for ' + name : 'Project note unavailable without a project') +
    (enabled ? '' : ' disabled') + ' aria-controls="agent-panel">' + ic('note') + '</button>';
}
export function thread(t: Row, style: 'quick'|'flat'|'threads'|'nested', query: string, active: boolean, index = 0, flags: ThreadFlags = {}, page?: Page) {
  const quick = style==='quick', flat = style==='flat' || style==='threads';
  const detail = quick || (flat && !!query.trim());
  const label = t.title || 'Untitled thread', name = providerName(t.provider);
  const tip = [label, t.project, name, t.branch, t.path, t.reason, flat && relativeAge(t.updated)].filter(Boolean).join(' · ');
  const context = '<span class="context"><span class="ell">'+highlight(t.project||'Unfiled',query)+'</span>'+
    (detail && t.branch?'<span class="dot"></span><span class="branch">'+ic('branch')+'<span class="ell">'+highlight(t.branch,query)+'</span></span>':'')+
    (t.reason && !['title','project','branch'].includes(t.reason.toLowerCase()) ? '<span class="ell reason">'+highlight(t.reason,query)+'</span>':'')+'</span>';
  const words = '<span class="words'+(flat && detail?' match':'')+'"><span class="subject ell">'+highlight(label,query)+'</span>'+(style==='nested'?'':context)+'</span>';
  const app = flat ? '<span class="source-glyph" title="'+esc(name)+'">'+symbol(t.provider)+'</span>' :
    '<span class="appName">'+symbol(t.provider)+name+'</span>';
  const time = '<span class="time">'+relativeAge(t.updated, undefined, flat)+'</span>';
  const summary = style==='threads' ?
    '<span class="thread-read" aria-hidden="true"></span>'+words+'<span class="thread-state" aria-hidden="true"></span>' : words;
  const content = quick ? tile(t.projectKey)+words+'<span class="spacer"></span>'+app+ic('enter','enter') :
    flat ? summary+app+time : '<span class="line">'+ic('bubble','bubble')+words+'</span>'+app+time+ic('arrow','arrow');
  const option = quick?' role="option" id="quick-row-'+index+'" tabindex="-1" aria-selected="'+active+'"':'';
  const classes = quick?'qrow':flat?'thread flat':'thread grid nested';
  const btn = '<button class="'+classes+(active?' active':'')+'"'+option+action('open',t.key)+attr(tip)+'>'+content+'</button>';
  const note = style==='threads' ? noteButton(t.projectKey, t.project, t.key, page) : '';
  return quick?btn:'<div class="row-shell">'+btn+flagButton(t,flags[t.key],'row')+note+'<button class="square row-action"'+action('thread-options',t.key)+attr('Options for '+label)+'>···</button></div>';
}
export function project(p: Project, open: boolean, active: string, all: boolean, flags: ThreadFlags = {}) {
  const path = p.path ? '<span class="project-path ell" title="'+esc(p.path)+'">'+esc(p.path.split(/[\\/]/).filter(Boolean).slice(-2).join('/'))+'</span>' : '';
  const title = '<span class="projectTitle">'+ic(open?'down':'right','chev')+tile(p.key)+'<span class="ell">'+esc(p.name)+'</span><span class="count">'+count(p.count,'thread')+'</span>'+path+'</span>';
  const meta = '<span class="appName">'+p.apps.map(symbol).join('')+'</span><span class="time">'+(p.updated?relativeAge(p.updated):'')+'</span>';
  const pin = '<button class="square pin '+(p.pinned?'saved':'')+'"'+action('pin-project',p.key)+attr('Pin options for '+p.name)+' aria-pressed="'+p.pinned+'">'+ic('pin')+'</button>';
  const options = '<button class="square row-action"'+action('project-options',p.key)+attr('Options for '+p.name)+'>···</button>';
  const children = open ? p.threads.map(t=>thread(t,'nested','',active===t.key,0,flags)).join('') +
    (!p.count?'<p class="group-note">No threads in this view</p>':'')+
    (p.count>p.threads.length?'<button class="nested more"'+action('more',p.key)+'>'+(all?'Show more threads':'Show all '+count(p.count,'thread'))+ic('down')+'</button>':'') : '';
  return '<section class="group '+(open?'unfold':'')+'"><div class="project"><button class="projectLink grid"'+action('expand',p.key)+attr([p.name,p.apps.map(providerName).join(' + '),p.path].filter(Boolean).join(' · '))+' aria-expanded="'+open+'">'+title+meta+'</button><span class="project-actions">'+options+pin+'</span></div>'+children+'</section>';
}
export function empty(title: string, description: string, button = '', key = '') {
  return '<div class="empty">'+ic('search')+'<h2>'+esc(title)+'</h2><p>'+esc(description)+'</p>'+(button?'<button class="ctl"'+action(key)+'>'+esc(button)+'</button>':'')+'</div>';
}
