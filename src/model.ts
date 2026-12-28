export const chatWidth = (value: unknown) => typeof value === 'number' && Number.isFinite(value)
  ? Math.min(560, Math.max(320, Math.round(value))) : 376;

export type Provider = 'all' | 'codex' | 'claude';
export type Mode = 'browse' | 'recent' | 'pinned' | 'archive' | 'hidden';
export type Sort = 'relevance' | 'activity' | 'name';
export type BrowseLayout = 'projects' | 'threads' | 'map';
export const deskLabels = {recent:'Recent',waiting:'Waiting',working:'Working',unread:'Unread',flags:'Flags',watches:'Watches'};
export type DeskFilter = keyof typeof deskLabels;
export type MapRange = 'today' | 'yesterday' | '3days' | 'week' | 'month';
/** A present key with an empty comment is still flagged. */
export type ThreadFlags = Record<string, string>;
export interface Rule {
  mode: Mode; provider: Provider; text: string; days: number; project: string;
  section: string; tag: string; sort: Sort; byApp: boolean;
}
export interface Org {
  pins: string[]; hidden: string[]; aliases: Record<string,string>; tags: Record<string,string[]>;
  recent: string[]; groups: Record<string,string>; split: string[];
}
export type AgentModels = {codex: string | null; opus: string};
export interface Prefs {
  browseLayout: BrowseLayout; mapRange: MapRange;
  factory: {root:string; hubs:Record<string,string>};
  agentModels: AgentModels;
  agentOpen: boolean; agentWidth: number;
  night: boolean; compact: boolean; folded: boolean; expanded: string[];
  org: Org; views: { name: string; rule: Rule; deskFilter?: DeskFilter }[];
}
export interface Row {
  key: string; title: string; project: string; projectKey: string; provider: string; branch: string;
  path: string; updated: number; archived: boolean; pinned: boolean; reason: string; section: string;
}
export interface Project {
  key: string; name: string; path: string; apps: string[]; members: string[]; count: number;
  updated: number; pinned: boolean; threads: Row[];
}
export interface Source {
  provider: string; state: 'ready'|'stale'|'unavailable'|'pending'; message: string;
  updated: number; projects: number; threads: number;
}
export interface MapLink { parent: string; child: string; kind: string }
/** A scheduled task. Its count can exceed the listed runs, which are in Page.results. */
export interface MapSchedule { key: string; name: string; parent: string; count: number; runs: string[] }
/** Rows are in Page.results. Faded ones have no activity in the range. */
export interface MapData { links: MapLink[]; schedules: MapSchedule[]; faded: string[]; omittedConnected: number }
export interface Page {
  notes: Record<string, string>; noted: string[];
  projects: Project[]; results: Row[]; total: number; choices: {key: string; name: string}[];
  sections: string[]; sources: Source[]; scope: string; map: MapData | null;
}
export const emptyPage = (): Page => ({projects: [], results: [], total: 0, choices: [], sections: [], sources: [], scope: '', map: null, notes: {}, noted: []});
export const defaultRule = (): Rule => ({
  mode: 'browse', provider: 'all', text: '', days: 0, project: '', section: '', tag: '', sort: 'relevance', byApp: false
});
const record = (value: unknown): Record<string, unknown> =>
  value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
const string = (value: unknown, max = 256) => typeof value === 'string' ? value.slice(0,max) : '';
const strings = (value: unknown, max = 10000) => Array.isArray(value) ?
  [...new Set(value.slice(0,max).map(v => string(v)).filter(Boolean))] : [];
function dict<T>(value: unknown, read: (item: unknown) => T) {
  const out: Record<string,T> = Object.create(null);
  for (const [key,item] of Object.entries(record(value))) {
    if (key && key.length <= 256) out[key] = read(item);
  }
  return out;
}
function choice<T extends string>(value: unknown, allowed: readonly T[], fallback: T): T {
  return allowed.includes(value as T) ? value as T : fallback;
}
function readRule(value: unknown): Rule {
  const v = record(value);
  return {mode: choice(v.mode,['browse','recent','pinned','archive','hidden'],'browse'),
    provider: choice(v.provider,['all','codex','claude'],'all'), text: string(v.text,1024), days: [1,7,30,90].includes(Number(v.days)) ? Number(v.days) : 0,
    project: string(v.project), section: string(v.section), tag: string(v.tag), sort: choice(v.sort,['relevance','activity','name'],'relevance'), byApp: v.byApp === true};
}
export function readPrefs(json: string, defaultNight = window.matchMedia('(prefers-color-scheme: dark)').matches): Prefs {
  let value: unknown;
  try { value = JSON.parse(json); } catch { value = {}; }
  const v = record(value), org = record(v.org), models = record(v.agentModels), factory = record(v.factory);
  const safeName = (value:unknown) => typeof value==='string' && value.length<=4096 ? value : '';
  const defaults = [
    {name: 'Today', rule: {...defaultRule(), days: 1}},
    {name: 'Release work', rule: {...defaultRule(), text: 'release'}},
    {name: 'Design', rule: {...defaultRule(), tag: 'design'}},
    {name: 'Research', rule: {...defaultRule(), tag: 'research'}}
  ];
  return {
    factory: {root:safeName(factory.root), hubs:dict(factory.hubs,safeName)},
    browseLayout: choice(v.browseLayout, ['projects', 'threads', 'map'], 'projects'),
    mapRange: choice(v.mapRange, ['today', 'yesterday', '3days', 'week', 'month'], 'week'),
    agentModels: {codex: string(models.codex) || null, opus: string(models.opus) || 'opus'},
    agentOpen: v.agentOpen === true, agentWidth: chatWidth(v.agentWidth),
    night: typeof v.night === 'boolean' ? v.night : defaultNight,
    compact: v.compact === true, folded: v.folded === true,
    expanded: Array.isArray(v.expanded) ? strings(v.expanded) : ['*'],
    org: {pins: strings(org.pins), hidden: strings(org.hidden), aliases: dict(org.aliases, string),
      groups: dict(org.groups, string), tags: dict(org.tags,v => strings(v,32)), recent: strings(org.recent,200), split: strings(org.split)},
    views: Array.isArray(v.views) ? v.views.slice(0,100).map(record).map(view => {
      const rule=readRule(view.rule), name=string(view.name,64), tab=view.deskFilter;
      if(record(view.rule).mode==='browse' && !rule.text.trim() && typeof tab==='string' && Object.hasOwn(deskLabels,tab)){
        return {name,rule,deskFilter:tab as DeskFilter};
      }
      return {name,rule};
    }).filter(v => v.name) : defaults
  };
}
export const providerName = (value: string) => value === 'codex' ? 'Codex' : value === 'claude' ? 'Claude' : 'All apps';
export const modeNames: Record<Mode,string> = {browse:'All projects', recent:'Recently opened', pinned:'Pinned', archive:'Archived', hidden:'Hidden projects'};
export const daysName = (days: number) => days === 1 ? 'Last 24 hours' : days ? 'Last ' + days + ' days' : 'Any time';
