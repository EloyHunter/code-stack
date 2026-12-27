import { defaultRule } from './model';
import type { AgentModels, Org, Page, Project, Row } from './model';

export type AgentId = 'codex' | 'opus';
export interface Agent {
  id: AgentId;
  models: string[];
  state: 'ready' | 'unknown' | 'missing' | 'signed_out' | 'blocked';
  hint: string;
  login: string;
}
export interface ChatSummary {
  id: string;
  title: string;
  agent: AgentId;
  archived: boolean;
  updated: number;
}
export interface Message {
  role: 'user' | 'assistant';
  agent: AgentId;
  text: string;
  at: number;
  context: boolean;
}
export interface ChatThread extends ChatSummary { messages: Message[] }
export type ChatInvoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
export const agentName = (id: AgentId) => id === 'codex' ? 'Codex' : 'Opus';
const encoder = new TextEncoder();
export const bytes = (value: string) => encoder.encode(value).length;
export const MAX_MESSAGE = 16000;
const MAX_CONTEXT = 24000;
export const suggestions = ['Which projects were active recently?', 'Help me plan my next coding session.'];
const sideSuggestions = ['How is this thread going?', 'Is anything waiting on me?'];

interface SideChat {
  key: string;
  title: string;
  updated: number;
  source: string | null;
  messages: Message[];
  previous: { agent: AgentId; thread: ChatThread | null; draft: string; context: string; error: string; browsing: boolean };
}

function sideHistory(messages: Message[]) {
  const pairs = [];
  let remaining = 32_000;
  for (let i = messages.length - 2; i >= 0 && pairs.length < 6; i -= 2) {
    const question = messages[i].text, answer = messages[i + 1].text;
    remaining -= bytes(question) + bytes(answer);
    if (remaining < 0) break;
    pairs.unshift({question, answer});
  }
  return pairs;
}

export function overviewQuery(scope: string, org: Org) {
  return { ...defaultRule(), sort: 'activity', scope, org, expanded: [], all: [], limit: 10000 };
}

function projectLabel(project: Project) {
  const label = project.name.trim();
  // A source or alias can use a filesystem path or an opaque source ID as its display name.
  const opaqueId = /[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}|[\da-f]{16,}|[0-7][\da-hjkmnp-tv-z]{25}|(?:thread|session|project|conversation|local)[_-][a-z\d_-]{16,}/i;
  const knownId = [project.key, ...project.members].some(key => key && (label === key || key.length >= 8 && label.includes(key)));
  if (!label || /[\\/:\p{C}]/u.test(label) || opaqueId.test(label) || knownId || label === project.path) {
    return 'Unnamed project';
  }
  return Array.from(label).slice(0, 100).join('');
}

export function workspaceOverview(page: Page, hidden: string[]) {
  const excluded = new Set(hidden);
  const active = page.projects.filter(p => p.count > 0 && !excluded.has(p.key) && !p.members.some(k => excluded.has(k)));
  const count = active.reduce((sum, p) => sum + p.count, 0);
  const heading = 'Workspace overview · ' + active.length + ' active projects · ' + count + ' active conversations';
  const lines = [heading];
  let used = bytes(heading);
  let listed = 0;
  for (const p of active) {
    const date = new Date(p.updated);
    const updated = p.updated > 0 && Number.isFinite(date.valueOf()) ? ' · ' + date.toISOString().slice(0, 10) : '';
    const line = projectLabel(p) + ' · ' + p.count + (p.count === 1 ? ' conversation' : ' conversations') + updated;
    const length = bytes(line) + 1;
    if (used + length > MAX_CONTEXT - 128) break;
    used += length;
    lines.push(line);
    listed++;
  }
  if (listed < active.length) lines.push('Additional active projects in totals: ' + (active.length - listed));
  if (page.projects.length === 10000) lines.push('Overview limited to the first 10,000 indexed projects.');
  return lines.join('\n');
}

type Flight = { request: string; text: string; context: boolean; agent: AgentId; stopping: boolean };
function requestId() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join('');
}
function issue(error: unknown, fallback: string) {
  // The chat command boundary returns user-facing, sanitized strings.
  return typeof error === 'string' && error.trim() ? error : fallback;
}

export class ChatSession {
  scope = '';
  available = false;
  agent: AgentId = 'codex';
  agents: Agent[] = [];
  private choices: AgentModels = {codex:null, opus:'opus'};
  thread: ChatThread | null = null;
  side: SideChat | null = null;
  history: ChatSummary[] = [];
  draft = '';
  context = '';
  preparing = false;
  pending: Flight | null = null;
  browsing = false;
  archived = false;
  loading = false;
  checking = false;
  error = '';
  private generation = 0;
  private statusVersion = 0;
  private viewVersion = 0;
  private attachVersion = 0;
  private drafts = new Map<string, string>();
  constructor(private invoke: ChatInvoke, private org: () => Org, private changed: () => void) {}

  reset(scope: string, available = true, choices: AgentModels = {codex:null, opus:'opus'}) {
    if (this.pending) void this.invoke('chat_cancel', {request: this.pending.request}).catch(() => {});
    this.generation++;
    this.statusVersion++;
    this.viewVersion++;
    this.attachVersion++;
    this.scope = scope;
    this.available = !!scope && available;
    this.agent = 'codex';
    this.choices = {...choices};
    this.agents = [];
    this.history = [];
    this.thread = null;
    this.side = null;
    this.pending = null;
    this.draft = this.context = this.error = '';
    this.browsing = this.archived = this.checking = this.preparing = this.loading = false;
    this.drafts.clear();
    this.changed();
  }
  get status() { return this.agents.find(agent => agent.id === this.agent); }
  get model() { return this.choices[this.agent]; }
  get models() {
    return this.agent === 'opus' ? ['opus'] : this.status?.models ?? [];
  }
  get modelAvailable() { return this.model === null || this.models.includes(this.model); }
  selectModel(model: string | null) {
    if (!this.available || this.pending || this.checking || this.loading || this.browsing || this.thread?.archived) return false;
    if (model !== null && !this.models.includes(model)) return false;
    if (this.agent === 'codex') this.choices.codex = model;
    else if (model === 'opus') this.choices.opus = model;
    else return false;
    this.error = '';
    this.changed();
    return true;
  }
  get canSend() {
    return this.available && !this.browsing && !this.thread?.archived && !this.pending && !this.loading && !this.preparing &&
      !this.checking && this.status?.state === 'ready' && this.modelAvailable &&
      !!this.draft.trim() && bytes(this.draft) <= MAX_MESSAGE;
  }
  async refreshAgents() {
    if (!this.available) return;
    const version = ++this.statusVersion;
    this.checking = true;
    this.changed();
    try {
      const agents = await this.invoke<Agent[]>('chat_agents');
      if (version === this.statusVersion) this.agents = agents;
    } catch {
      if (version === this.statusVersion) this.agents = [];
    } finally {
      if (version === this.statusVersion) { this.checking = false; this.changed(); }
    }
  }
  get canSuggest() {
    return this.available && !this.thread && !this.side?.messages.length && !this.pending && !this.loading && !this.browsing && !this.preparing && !this.draft;
  }
  get suggestions() { return this.side ? sideSuggestions : suggestions; }
  async suggest(index: number) {
    if (!this.canSuggest || !Number.isInteger(index) || !this.suggestions[index]) return;
    this.draft = this.suggestions[index];
    this.changed();
    if (!this.side && index === 0 && !this.context) await this.attach();
  }
  select(agent: AgentId) {
    if (this.side || !this.available || this.pending || this.loading) return;
    this.agent = agent;
    this.error = '';
    this.changed();
  }
  detach() {
    this.attachVersion++;
    this.context = '';
    this.preparing = false;
    this.changed();
  }
  async attach() {
    if (this.side || !this.available || this.pending || this.loading || this.thread?.archived || this.browsing) return;
    const version = ++this.attachVersion;
    const query = overviewQuery(this.scope, this.org());
    this.error = this.context = '';
    this.preparing = true;
    this.changed();
    try {
      const page = await this.invoke<Page>('dashboard', {query});
      if (version !== this.attachVersion) return;
      if (page.scope !== this.scope) throw new Error();
      this.context = workspaceOverview(page, query.org.hidden);
    } catch {
      if (version === this.attachVersion) this.error = 'Couldn’t prepare the workspace overview. Try attaching it again.';
    } finally {
      if (version === this.attachVersion) { this.preparing = false; this.changed(); }
    }
  }
  private remember() {
    const key = this.thread?.id || '';
    if (this.draft) this.drafts.set(key, this.draft); else this.drafts.delete(key);
  }
  private showThread(thread: ChatThread | null) {
    this.remember();
    this.thread = thread;
    this.draft = this.drafts.get(thread?.id || '') || '';
    if (thread) this.agent = thread.agent;
    this.browsing = false;
    this.error = '';
    this.detach();
  }
  newThread() {
    if (this.side || !this.available || this.pending || this.loading) return;
    this.viewVersion++;
    this.showThread(null);
  }
  startSide(scope: string, row: Row) {
    if (!this.available || this.scope !== scope || row.archived || !/^[0-9a-f]{64}$/.test(row.key) ||
        (row.provider !== 'codex' && row.provider !== 'claude')) return 'Refresh the Map and select the thread again.';
    if (this.side?.key === row.key) return '';
    if (this.pending || this.loading || this.preparing) return 'Wait for Agent to finish before starting a side chat.';
    if (this.side && (this.draft || this.side.messages.length)) return 'End the current side chat before starting another.';
    const {agent, thread, draft, context, error, browsing} = this;
    const previous = this.side?.previous ?? {agent, thread, draft, context, error, browsing};
    this.side = {key:row.key, title:row.title || 'Untitled thread', updated:row.updated, source:null, messages:[], previous};
    this.agent = row.provider === 'claude' ? 'opus' : 'codex';
    this.thread = null;
    this.browsing = false;
    this.draft = this.context = this.error = '';
    this.changed();
    return '';
  }
  endSide() {
    if (!this.side || this.pending) return;
    Object.assign(this, this.side.previous);
    this.side = null;
    this.changed();
  }
  invalidateContext() {
    if (this.side) this.side.previous.context = '';
    if (this.context || this.preparing) this.detach();
  }
  closeHistory() {
    if (!this.browsing || this.loading) return;
    this.viewVersion++;
    this.browsing = false;
    this.error = '';
    this.changed();
  }
  private async readView(work: (current: () => boolean) => Promise<void>) {
    if (this.side || !this.available || this.pending || this.loading) return;
    const version = ++this.viewVersion;
    const current = () => version === this.viewVersion;
    this.loading = true;
    this.error = '';
    this.changed();
    try { await work(current); }
    catch (error) { if (current()) this.error = issue(error, 'Couldn’t read Code Stack chat history.'); }
    finally { if (current()) { this.loading = false; this.changed(); } }
  }
  list(archived = false) {
    return this.readView(async current => {
      this.browsing = true;
      this.archived = archived;
      this.changed();
      const items = await this.invoke<ChatSummary[]>('chat_list', {scope: this.scope});
      if (current()) this.history = items;
    });
  }
  open(id: string) {
    return this.readView(async current => {
      const thread = await this.invoke<ChatThread>('chat_get', {scope: this.scope, id});
      if (current()) this.showThread(thread);
    });
  }
  archive(id: string, archived: boolean) {
    return this.readView(async current => {
      await this.invoke('chat_archive', {scope: this.scope, id, archived});
      if (!current()) return;
      this.history = this.history.map(t => t.id === id ? {...t, archived} : t);
      if (this.thread?.id === id) this.thread = {...this.thread, archived};
    });
  }
  async send() {
    if (!this.canSend) return;
    const generation = this.generation;
    const {agent, scope, context, model} = this;
    const id = this.thread?.id || null;
    const text = this.draft.trim();
    const request = requestId();
    this.pending = {request, agent, text, context: !!context, stopping: false};
    this.error = '';
    this.changed();
    try {
      const side = this.side;
      if (side) {
        const result = await this.invoke<{source:string; answer:string}>('chat_side', {
          scope, key:side.key, agent, model, text, request, source:side.source, recent:sideHistory(side.messages)
        });
        if (generation !== this.generation || this.side !== side) return;
        side.source = result.source;
        side.messages.push({role:'user', agent, text, at:Date.now(), context:false},
          {role:'assistant', agent, text:result.answer, at:Date.now(), context:false});
        this.draft = '';
        return;
      }
      const thread = await this.invoke<ChatThread>('chat_send', {scope, id, agent, model, text, context, request});
      if (generation !== this.generation) return;
      this.drafts.delete(id || '');
      this.draft = this.context = '';
      this.thread = thread;
    } catch (error) {
      if (generation === this.generation) this.error = issue(error, 'The reply wasn’t saved. Your draft is ready to retry.');
    } finally {
      if (generation === this.generation) { this.pending = null; this.changed(); }
    }
  }
  async stop() {
    const run = this.pending;
    if (!run || run.stopping) return;
    run.stopping = true;
    this.changed();
    try { await this.invoke('chat_cancel', {request: run.request}); }
    catch (error) {
      if (this.pending === run) {
        run.stopping = false;
        this.error = issue(error, 'Couldn’t stop the reply. Try Stop again.');
        this.changed();
      }
    }
  }
}
