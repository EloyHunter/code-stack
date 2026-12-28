import type { ChatInvoke } from './chat-model';

export interface NoteTarget { scope: string; key: string; membership: string }
export interface Note { id: string; revision: number; text: string; updated: number }
interface NoteState { note: Note | null; choices: Note[]; version: string }
interface Replacement { base: Note; text: string; typing: number }

interface Draft { scope: string; membership: string; name: string; text: string }

// Never use a title to recover ownership. A parked draft is only available
// for manual copying, even when its previous group no longer exists.
export class NoteDrafts {
  private entries: Draft[] = [];
  list(scope: string) { return this.entries.filter(d => d.scope === scope); }
  saved(target: NoteTarget, text: string) {
    this.entries = this.entries.filter(d => d.scope !== target.scope ||
      d.membership !== target.membership || d.text !== text);
  }
  park(target: NoteTarget, name: string, text: string) {
    this.saved(target, text);
    this.entries.unshift({scope:target.scope, membership:target.membership, name, text});
  }
}

// One session belongs to one verified profile and set of project members.
// Overlapping autosave, switch and send requests all drain the same writer.
export class NoteEditor {
  note: Note | null = null;
  choices: Note[] = [];
  draft = '';
  loading = false;
  comparing = false;
  error = '';
  private version = '';
  private writer: Promise<boolean> | null = null;
  private timer?: ReturnType<typeof setTimeout>;
  private disposed = false;
  private unconfirmed = false;
  private typing = 0;
  private uncertain?: Replacement;

  constructor(readonly target: NoteTarget, private invoke: ChatInvoke, private change: () => void) {}

  get needsCheck() { return !!this.uncertain; }
  get dirty() { return !!this.note && (this.needsCheck || this.unconfirmed || this.draft !== this.note.text); }
  get saving() { return !!this.writer; }

  async load(choice?: string, recover?: string) {
    if (this.loading || this.disposed || this.writer || this.needsCheck) return;
    this.loading = true;
    this.error = '';
    this.change();
    try {
      const edit = choice === undefined ? null : {kind:'choose', id:choice, version:this.version};
      const state = await this.invoke<NoteState>('project_note', {target:this.target, edit});
      if (this.disposed) return;
      this.version = state.version;
      this.choices = state.choices;
      this.note = state.note;
      this.unconfirmed = false;
      this.draft = recover ?? this.note?.text ?? '';
      this.comparing = this.dirty;
    } catch (err) {
      this.error = typeof err === 'string' ? err : 'Couldn’t read this project note.';
    } finally {
      this.loading = false;
      if (!this.disposed) this.change();
    }
  }

  type(text: string) {
    if (!this.note || this.disposed || this.loading) return;
    this.typing++;
    this.draft = text;
    clearTimeout(this.timer);
    if (!this.dirty) this.error = '';
    if (!this.error && !this.comparing && !this.writer && this.dirty) {
      this.timer = setTimeout(() => void this.flush(), 450);
    }
    this.change();
  }

  flush(): Promise<boolean> {
    clearTimeout(this.timer);
    if (this.writer) return this.writer;
    if (this.disposed || this.comparing || this.loading || this.needsCheck) return Promise.resolve(false);
    if (!this.dirty) return Promise.resolve(true);
    this.error = '';
    return this.track(this.write());
  }

  private track(write: Promise<boolean>) {
    this.writer = write.finally(() => {
      this.writer = null;
      if (!this.disposed) this.change();
    });
    this.change();
    return this.writer;
  }

  canReplace(base: Note) {
    return !this.disposed && !this.loading && !this.writer && !this.comparing && !this.error && !this.dirty &&
      !!this.note && this.note.id === base.id && this.note.revision === base.revision && this.note.text === base.text;
  }

  // Apply and Undo share the autosave lock and close guard. The proposed
  // text stays outside the draft until the exact revision is committed.
  async replace(base: Note, text: string) {
    if (!this.canReplace(base)) return;
    clearTimeout(this.timer);
    return this.trackReplacement({base,text,typing:this.typing},true);
  }

  async recheckReplacement() {
    if (!this.uncertain || this.disposed || this.writer) return;
    return this.trackReplacement(this.uncertain,false);
  }

  private async trackReplacement(change: Replacement, write: boolean) {
    this.error = '';
    const pending = this.replaceOnce(change,write);
    await this.track(pending.then(saved=>!!saved && !this.dirty));
    return pending;
  }

  private async replaceOnce(change: Replacement, write: boolean) {
    const {base,text,typing} = change;
    const request = async (edit: object | null) => {
      try {
        return (await this.invoke<NoteState>('project_note',{target:this.target,edit})).note;
      } catch { return null; }
    };
    // IPC can fail after commit. Verify through the same guarded target,
    // without resubmitting either version or autosaving the stale draft.
    let note = write ? await request({kind:'save',id:base.id,revision:base.revision,text}) : null;
    if (!note && !this.disposed) note = await request(null);
    if (this.disposed) return;
    if (!note) {
      this.uncertain = change;
      this.error = 'Save status unknown. Check the saved note before continuing.';
      return;
    }
    this.uncertain = undefined;
    this.note = note;
    const confirmed = note.revision === base.revision + 1 && note.text === text &&
      (base.id ? note.id === base.id : base.revision === 0 && !!note.id);
    if (confirmed && typing === this.typing) this.draft = note.text;
    // Concurrent typing or a different saved revision needs an explicit
    // choice. The user's draft remains in the editor throughout.
    this.comparing = this.dirty;
    return confirmed ? note : undefined;
  }

  async flushForExit() {
    if (this.loading || this.disposed || (this.dirty && this.error)) return false;
    if (!this.dirty && !this.writer) return true;
    return await this.flush() && !this.dirty && !this.disposed;
  }

  private async write() {
    while (!this.disposed && this.note && this.dirty) {
      const edit = {kind:'save', id:this.note.id, revision:this.note.revision, text:this.draft};
      try {
        const {note} = await this.invoke<NoteState>('project_note', {target:this.target, edit});
        if (!note || this.disposed) return false;
        this.note = note;
        this.unconfirmed = false;
        this.change();
      } catch (err) {
        // Even a revert to the pre-write value needs reconfirmation. A
        // rejected IPC reply does not establish what the database contains.
        this.unconfirmed = true;
        this.error = typeof err === 'string' ? err : 'Couldn’t save the note on this device.';
        return false;
      }
    }
    return !this.disposed;
  }

  dispose() {
    this.disposed = true;
    clearTimeout(this.timer);
  }
}

export function findNoteButton(buttons: Iterable<HTMLButtonElement>, key: string, origin: string) {
  return Array.from(buttons).find(b => !b.disabled && b.dataset.key === key && b.dataset.origin === origin);
}
