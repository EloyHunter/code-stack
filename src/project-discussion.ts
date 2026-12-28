import { bytes, MAX_MESSAGE } from './chat-model';
import type { AgentId, ChatInvoke } from './chat-model';
import type { Note, NoteEditor } from './project-note';
import type { Org, Rule } from './model';

export type ProjectQuery = Omit<Rule,'mode'> & {
  mode: string; range?: string; scope: string; org: Org; limit: number; expanded: string[]; all: string[];
};
interface Match { handle: string; title: string; provider: string; updated: number }
interface Preview {
  token: string; scope: string; context: string; blocked: boolean; reset: boolean;
  noteId: string; revision: number; total: number; threads: Match[]; withheld: number;
  bounds: string; metadataBytes: number; historyBytes: number;
}
interface Exchange { question: string; answer: string; localOnly?: boolean }
interface Reply { answer: string; proposal?: string | null; localOnly?: boolean }
interface NoteChange { base: Note; text: string; undo: boolean }

// Extract only complete outcome sentences. A single sentence or a short
// excerpt with no clear outcome must not become a verbatim attachment.
export function outcomeSummary(raw: string) {
  if (bytes(raw) > 12_000 || raw.includes('\0')) throw new Error('Use an excerpt up to 12,000 UTF-8 bytes.');
  const sentences = raw.trim().split(/(?<=[.!?])\s+|\n+/u).map(s=>s.trim()).filter(Boolean);
  const result: string[] = [];
  const outcome = /\b(agreed|approved|blocked|chose|completed|confirmed|decided|deferred|failed|fixed|implemented|merged|passed|rejected|removed|resolved|reverted|shipped|tested|verified|works|working|broken|pending|next steps?|remaining|decision|outcome)\b/i;
  for (const line of sentences) {
    if (result.length >= Math.min(2,sentences.length-1)) break;
    if (outcome.test(line) && bytes([...result,line].join(' ')) <= 600) result.push(line);
  }
  const summary = result.join(' ');
  if (!summary || summary === raw.trim()) throw new Error('Include an outcome and some surrounding context in separate sentences.');
  return summary;
}

export class ProjectDiscussion {
  query?: ProjectQuery;
  agent: AgentId = 'codex';
  preview?: Preview;
  private exchanges: Exchange[] = [];
  evidence = new Map<string,string>();
  candidate?: {handle: string; text: string};
  pending = '';
  loading = false;
  writing = false;
  error = '';
  private suggested?: NoteChange;
  private previous?: NoteChange;
  private current = '';
  private question = '';
  private approval = '';
  private reviewVersion = 0;
  private generation = 0;
  private disposed = false;
  private checking?: Promise<void>;

  constructor(readonly editor: NoteEditor, private invoke: ChatInvoke, private change: () => void) {}
  get history() { return this.preview && !this.loading ? this.exchanges : []; }
  clearHistory() { this.exchanges = []; this.suggested = this.previous = undefined; this.forgetReview(); }
  private get revision() { return this.suggested ?? this.previous; }
  get noteChange() { return this.preview && !this.loading ? this.revision : undefined; }
  get proposal() { return this.noteChange?.undo ? undefined : this.noteChange; }
  get canReplace() {
    const change = this.noteChange;
    return !!change && !this.pending && !this.writing && !this.staleNote && this.editor.canReplace(change.base);
  }
  discard() {
    if (this.pending || this.writing || this.editor.needsCheck || !this.noteChange) return;
    if (this.suggested) this.suggested = undefined;
    else this.previous = undefined;
    this.error = '';
    this.change();
  }
  apply() { return this.replace('apply'); }
  undo() { return this.replace('undo'); }
  recheck() { return this.replace('check'); }
  private async replace(action: 'apply'|'undo'|'check') {
    if (this.disposed || this.writing || this.pending) return;
    const check = action === 'check';
    // The editor can verify an uncertain write even when the discussion
    // preview is unavailable. Never recreate Undo across a scope change.
    const change = check ? this.revision : this.noteChange;
    if (check ? !this.editor.needsCheck : !change || change.undo !== (action === 'undo') || !this.canReplace) return;
    this.writing = true;
    this.forgetReview();
    const saved = check ? await this.editor.recheckReplacement() : await this.editor.replace(change!.base,change!.text);
    this.writing = false;
    if (this.disposed) return;
    if (!change || this.revision !== change) {
      if (this.query) await this.refresh();
      else this.change();
      return;
    }
    if (saved) {
      this.suggested = undefined;
      this.previous = change.undo ? undefined : {base:saved,text:change.base.text,undo:true};
    }
    await this.refresh(saved || this.editor.needsCheck ? '' : 'Review the saved note before retrying this update.');
  }
  get draft() { return this.question; }
  set draft(value: string) { this.question = value; this.forgetReview(); this.change(); }
  get prompt() { return !this.preview || this.loading || this.preview.blocked ? '' : this.preview.context + this.question; }
  get staleNote() {
    const p = this.preview, n = this.editor.note;
    return !!p && p.noteId !== undefined && (p.noteId !== n?.id || p.revision !== n?.revision);
  }
  get ready() {
    const e = this.editor;
    return !this.disposed && !this.pending && !this.loading && !this.writing && !this.proposal && !!this.preview && !this.preview.blocked &&
      !!e.note && !e.dirty && !e.saving && !e.loading && !e.comparing && !this.staleNote && !e.error &&
      !!this.question.trim() && bytes(this.question) <= MAX_MESSAGE && !this.question.includes('\0');
  }
  get canSend() { return this.ready && !!this.approval; }
  private forgetReview() {
    this.reviewVersion++;
    if (this.approval) this.cancelRequest(this.approval);
    this.approval = '';
  }
  async review(accept = true) {
    this.forgetReview();
    if (!accept || !this.ready) { this.change(); return; }
    const version = this.reviewVersion;
    try {
      const request = await this.invoke<string>('project_review',{token:this.preview!.token,text:this.question});
      if (version === this.reviewVersion && this.ready) this.approval = request;
      else this.cancelRequest(request);
    } catch {
      if (version === this.reviewVersion) this.error = 'Review failed. Check the request again.';
    }
    if (version !== this.reviewVersion) return;
    this.change();
  }
  private data() {
    return {agent:this.agent, query:this.query, scope:this.current, evidence:Object.fromEntries(this.evidence),
      history:this.exchanges.filter(m=>!m.localOnly).map(({question,answer})=>({question,answer}))};
  }
  private clearScope() {
    this.cancel();
    this.current = this.question = '';
    this.candidate = undefined;
    this.evidence.clear();
    this.clearHistory();
  }
  invalidate() {
    this.generation++;
    this.clearScope();
    this.loading = false;
    this.preview = this.query = undefined;
    this.error = '';
    this.change();
  }
  async open(query: ProjectQuery, agent = this.agent) {
    if (this.disposed) return;
    const key = ({limit, expanded, all, ...scope}: ProjectQuery) => JSON.stringify(scope);
    if (this.query && (agent !== this.agent || key(query) !== key(this.query))) this.invalidate();
    this.query = structuredClone(query);
    this.agent = agent;
    await this.refresh();
  }
  refresh(message = ''): Promise<void> {
    return this.checking = this.prepare(message);
  }
  private async prepare(message: string): Promise<void> {
    if (this.disposed || !this.query) return;
    const serial = ++this.generation;
    const noteAtStart = this.editor.note;
    this.loading = true;
    this.error = message;
    this.forgetReview();
    this.change();
    try {
      const preview = await this.invoke<Preview>('project_preview', {target:this.editor.target,data:this.data()});
      if (this.disposed || serial !== this.generation) return;
      // Autosave may have succeeded while the earlier snapshot was in
      // flight. Only a local revision change triggers this extra read.
      const note = this.editor.note;
      if (note && note !== noteAtStart && (preview.revision !== note.revision || preview.noteId !== note.id)) {
        return this.refresh(message);
      }
      if (preview.reset || (this.current && this.current !== preview.scope)) {
        this.clearScope();
        this.error = 'The matching conversations changed. Started a new discussion.';
      }
      this.current = preview.scope;
      // Local-only exchanges still count toward this session's
      // six-exchange history limit.
      this.preview = this.exchanges.length > 6 ? {...preview,blocked:true} : preview;
    } catch (err) {
      if (serial !== this.generation) return;
      // Keep a completed reply and the draft private until a new snapshot
      // confirms this same scope. Failure never authorizes another Send.
      this.preview = undefined;
      this.error = typeof err === 'string' ? err : 'Couldn’t prepare this project preview.';
      if (this.exchanges.length) this.error += ' Refresh to verify the scope and recover this discussion.';
    } finally {
      if (serial === this.generation) { this.loading = false; this.change(); }
    }
  }
  noteChanged() {
    this.forgetReview();
    if (!this.pending && !this.loading && !this.writing && this.editor.note && !this.editor.dirty && !this.editor.saving && this.staleNote) {
      void this.refresh();
    } else this.change();
  }
  summarize(handle: string, raw: string) {
    this.candidate = undefined;
    if (this.pending || this.loading || this.writing || !this.preview?.threads.some(row=>row.handle===handle)) return;
    try {
      this.candidate = {handle,text:outcomeSummary(raw)};
      this.error = '';
    } catch (err) {
      this.error = err instanceof Error ? err.message : 'Choose another excerpt.';
    }
    this.change();
  }
  async include(handle: string, attach: boolean) {
    if (this.pending || this.loading || this.writing || !this.preview?.threads.some(row=>row.handle===handle)) return;
    if (attach) {
      if (this.candidate?.handle !== handle) return;
      this.evidence.set(handle,this.candidate.text);
    } else this.evidence.delete(handle);
    this.candidate = undefined;
    // An earlier answer could quote evidence the owner has just removed.
    this.clearHistory();
    await this.refresh();
  }
  async send() {
    if (!this.canSend) return;
    const request = this.pending = this.approval, token = this.preview!.token, text = this.question;
    const base = this.editor.note!;
    this.approval = this.error = '';
    this.reviewVersion++;
    this.change();
    let message = '';
    try {
      const flushed = await this.editor.flush();
      if (this.pending !== request) return;
      if (!flushed || this.editor.dirty || this.staleNote || token !== this.preview?.token || this.loading) {
        this.cancelRequest(request);
        message = 'Review the latest saved note before sending.';
      } else {
        const response = await this.invoke<Reply>('project_send',
          {target:this.editor.target,data:this.data(),token,text,request});
        // An index notification can race a successful provider response.
        // Don't display it until the newest local scope check has settled.
        while (this.loading && this.pending === request) await this.checking;
        if (this.pending !== request || this.disposed) return;
        // A proposal belongs to the note that was actually reviewed. A
        // concurrent edit must never silently rebase it onto newer text.
        const {answer,proposal,localOnly} = response;
        if (typeof proposal === 'string' && proposal !== base.text) {
          this.suggested = {base,text:proposal,undo:false};
        }
        this.exchanges.push({question:text,answer,localOnly:!!localOnly || typeof proposal==='string'});
        this.question = '';
      }
    } catch (err) {
      message = typeof err === 'string' ? err : 'The project reply could not be completed.';
    } finally {
      if (this.pending === request) {
        this.pending = '';
        await this.refresh(message);
      }
    }
  }
  private cancel() {
    const request = this.pending;
    this.pending = '';
    if (request) this.cancelRequest(request);
  }
  private cancelRequest(request: string) {
    void this.invoke('chat_cancel',{request}).catch(()=>{});
  }
  stop() {
    this.cancel();
    this.error = 'Reply stopped. Review before sending again.';
    this.noteChanged();
  }
  dispose() {
    this.disposed = true;
    this.generation++;
    this.clearScope();
  }
}
