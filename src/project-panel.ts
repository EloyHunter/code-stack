import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { escapeHtml as esc } from './helpers.mjs';
import { ic } from './icons';
import { findNoteButton, NoteDrafts, NoteEditor } from './project-note';
import { projectConversation } from './project-discussion-view';
import type { ProjectQuery } from './project-discussion';
import type { Page } from './model';
import type { Note, NoteTarget } from './project-note';

export function createProjectPanel(host: HTMLElement, mode: (open: boolean) => void,
                                   saved: (target: NoteTarget, filled: boolean) => void) {
  host.innerHTML = '<div class="chat-header"><span class="chat-heading-icon">' + ic('note') +
    '</span><h2 class="ell"></h2><button type="button" class="square spacer" data-note="close" aria-label="Close project note">' +
    ic('x') + '</button></div><div class="project-editor"><div class="flex"><label for="note-text">Project note</label>' +
    '<span class="spacer" role="status" id="note-status"></span></div>' +
    '<textarea id="note-text" rows="7" placeholder="Write a note for this project…" aria-describedby="note-status"></textarea>' +
    '<div id="note-options"></div><details id="note-drafts" hidden></details></div><div id="project-discussion"></div>';
  const field = host.querySelector('textarea')!, title = host.querySelector('h2')!;
  const status = host.querySelector<HTMLElement>('#note-status')!, options = host.querySelector<HTMLElement>('#note-options')!;
  const closeButton = host.querySelector<HTMLButtonElement>('[data-note="close"]')!;
  const feed = document.getElementById('feed')!;
  const drafts = new NoteDrafts(), recovery = host.querySelector<HTMLDetailsElement>('#note-drafts')!;
  const discussionHost = host.querySelector<HTMLElement>('#project-discussion')!;
  let conversation: ReturnType<typeof projectConversation> | undefined;
  let query: ProjectQuery | null = null, page: Page;
  let editor: NoteEditor | undefined, last: Note | null = null, serial = 0;
  let origin = '', fromDesk = false, top = 0, details = 0;
  let closing = false, guarded = false, guardQueue = Promise.resolve();

  // Arm only after the listener is ready and before the first editable
  // field appears. Native Quit and window close share one pending ticket.
  const listening = listen<number>('project-note-close', async ({payload:ticket}) => {
    if (closing) return;
    const e = editor;
    closing = true;
    draw();
    const ok = !e || await e.flushForExit();
    try {
      if (await invoke<boolean>('finish_note_close',{ticket,saved:ok && editor===e})) return;
    } catch {
      if (e && !e.error) e.error = 'Couldn’t close the window. Try closing again.';
    }
    closing = false;
    draw();
    if (editor) focus();
  }, {target:'main'}).then(() => true, () => false);
  function protect(active: boolean) {
    const next = guardQueue.then(async () => {
      if (guarded === active) return;
      if (active && !await listening) throw new Error();
      await invoke('guard_project_note',{active});
      guarded = active;
    });
    guardQueue = next.catch(() => {});
    return next;
  }

  function showDrafts(e: NoteEditor) {
    const entries = drafts.list(e.target.scope);
    recovery.hidden = !entries.length;
    recovery.innerHTML = entries.length ? '<summary>Unsaved drafts (' + entries.length + ')</summary>' +
      '<p>Available to copy until you quit. No draft is attached to this note.</p>' +
      entries.map(d => '<div><strong>' + esc(d.name) + '</strong><pre tabindex="0"></pre>' +
        '<button type="button" class="text" data-note="copy">Copy draft</button></div>').join('') : '';
    recovery.querySelectorAll('pre').forEach((pre,i) => { pre.textContent = entries[i].text; });
  }
  async function copyDraft(button: HTMLElement) {
    const pre = button.parentElement!.querySelector('pre')!;
    try {
      await navigator.clipboard.writeText(pre.textContent ?? '');
      button.textContent = 'Copied';
    } catch {
      if (!pre.isConnected) return;
      pre.focus();
      window.getSelection()?.selectAllChildren(pre);
      button.textContent = 'Selected. Use Copy.';
    }
  }

  function focus() {
    (field.hidden ? options.querySelector('button') ?? closeButton : field).focus({preventScroll:true});
  }
  function draw() {
    const e = editor;
    if (!e) return;
    discussionHost.inert = closing;
    if (!e.note) {
      conversation?.dispose();
      conversation = undefined;
    } else if (!conversation) {
      conversation = projectConversation(discussionHost,e,title.title);
      conversation.update(query,page);
    } else conversation.noteChanged();
    if (e.note && e.note !== last) {
      last = e.note;
      drafts.saved(e.target, e.note.text);
      showDrafts(e);
      saved(e.target, !!e.note.text);
    }
    field.hidden = !e.note;
    field.readOnly = e.loading || closing;
    if (field.value !== e.draft) field.value = e.draft;
    status.textContent = e.loading ? 'Loading…' : e.needsCheck ? (e.saving?'Checking…':'Unconfirmed') :
      e.error ? 'Retry' : e.comparing ? 'Review draft' :
      !e.note ? 'Choose a note' : e.saving || e.dirty ? 'Saving…' : 'Saved';
    let html = '';
    if (e.needsCheck && !e.saving) {
      html = '<p role="alert">' + esc(e.error) + '</p><button class="ctl" data-note="verify">Check saved note</button>';
    } else if (e.error) {
      html = '<p role="alert">' + esc(e.error) + '</p><button class="ctl" data-note="retry">Retry</button>' +
        (e.note ? '<button class="ctl" data-note="review">Compare saved note</button>' : '');
    } else if (!e.loading && e.choices.length) {
      html = '<p>Project grouping changed. Start with a copy below or a blank note. Originals stay on this device.</p>' +
        e.choices.map(n => '<div class="note-choice"><pre>' + esc(n.text || '(Blank note)') +
          '</pre><button class="ctl" data-note="choose" data-id="' + esc(n.id) + '">Copy note · ' +
          esc(new Date(n.updated).toLocaleString()) + '</button></div>').join('') +
        '<button class="ctl" data-note="choose" data-id="">Start blank</button>';
    } else if (!e.loading && e.comparing) {
      html = '<p>Your unsaved draft is above. Compare it with the saved note below before choosing.</p><pre>' +
        esc(e.note?.text || '(Blank note)') + '</pre><button class="ctl" data-note="keep">Save my draft</button>' +
        '<button class="ctl" data-note="restore">Use saved note</button>';
    }
    if (e.dirty && (e.error || e.comparing)) {
      html += '<button class="text" data-note="park">' +
        (e.needsCheck?'Close and keep local copies until quit':'Close and keep draft until quit') + '</button>' +
        '<button class="text" data-note="discard">Discard unsaved draft</button>';
    }
    if (options.innerHTML !== html) options.innerHTML = html;
  }
  function detach(discard = false) {
    conversation?.dispose();
    conversation = undefined;
    if (!discard && editor && (editor.dirty || editor.saving)) {
      if (editor.needsCheck && editor.note && editor.note.text !== editor.draft) {
        drafts.park(editor.target, title.title + ' · Before update', editor.note.text);
      }
      drafts.park(editor.target, title.title, editor.draft);
    }
    editor?.dispose();
    editor = undefined;
    last = null;
    recovery.open = false;
    recovery.hidden = true;
    recovery.textContent = '';
    field.value = title.title = title.textContent = status.textContent = options.textContent = '';
  }
  async function load(e: NoteEditor, choice?: string, recover?: string) {
    if (!guarded || !e.note) {
      e.loading = true;
      draw();
      try { await protect(true); }
      catch {
        if (editor !== e) return;
        e.loading = false;
        e.error = 'Couldn’t protect edits when closing. Retry before writing.';
        draw();
        return;
      }
      if (editor !== e) return;
      e.loading = false;
    }
    await e.load(choice, recover);
    if (editor !== e) return;
    if (!e.note && !e.error) {
      if (recover !== undefined) drafts.park(e.target, title.title, recover);
      showDrafts(e);
    }
    focus();
  }
  async function open(target: NoteTarget, owner: HTMLElement) {
    if (closing) return;
    const ticket = ++serial;
    if (editor && (editor.dirty || editor.saving) && !await editor.flush()) return;
    if (ticket !== serial || closing) return;
    detach();
    origin = owner.dataset.origin!;
    fromDesk = !!owner.closest('#brief');
    top = feed.scrollTop;
    details = feed.querySelector('.map-details')?.scrollTop ?? 0;
    title.textContent = title.title = owner.dataset.project!;
    editor = new NoteEditor(target, invoke, draw);
    mode(true);
    closeButton.focus({preventScroll:true});
    requestAnimationFrame(() => requestAnimationFrame(() => {
      if (ticket !== serial) return;
      feed.scrollTop = top;
      feed.querySelector('.map-details')?.scrollTo(0, details);
    }));
    await load(editor);
  }
  async function close(restore = true, decision?: 'park' | 'discard') {
    if (closing) return false;
    const e = editor, ticket = ++serial;
    if (!e) return true;
    if (!decision && (e.dirty || e.saving) && !await e.flush()) return false;
    if (ticket !== serial || closing) return false;
    detach(decision === 'discard');
    void protect(false).catch(() => {});
    mode(false);
    if (restore) {
      const returnFocus = () => {
        if (ticket !== serial) return;
        const visible = (button: HTMLButtonElement) => button.offsetWidth && !button.closest('[inert]');
        const buttons = document.querySelectorAll<HTMLButtonElement>('#brief .project-note-button,#feed .project-note-button');
        const node = findNoteButton(Array.from(buttons).filter(visible), e.target.key, origin);
        const row = Array.from(feed.querySelectorAll<HTMLButtonElement>('.desk-select'))
          .find(b => b.dataset.key === origin && visible(b));
        if (node || row) {
          feed.scrollTop = top;
          feed.querySelector('.map-details')?.scrollTo(0, details);
        }
        // A narrow inspector may still cover the list while composing.
        const close = document.querySelector<HTMLButtonElement>('#brief [data-brief="close"]');
        (node ?? row ?? (close && visible(close) ? close : feed)).focus({preventScroll:true});
      };
      // The Desk inspector can be inert or absent until the chat visibility
      // change is observed. Retry after that mutation, even without a frame.
      returnFocus();
      const fallback = document.activeElement;
      const retry = () => {
        if (document.activeElement === fallback || document.activeElement === document.body) returnFocus();
      };
      if (fromDesk) window.setTimeout(retry,0);
      else requestAnimationFrame(() => requestAnimationFrame(retry));
    }
    return true;
  }
  field.oninput = () => editor?.type(field.value);
  host.onclick = event => {
    const button = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-note]') : null;
    const e = editor;
    if (!button || !e || closing) return;
    switch (button.dataset.note) {
      case 'close': void close(); break;
      case 'choose': void load(e, button.dataset.id); break;
      case 'verify': void conversation?.recheck(); break;
      case 'retry': if (e.note) void e.flush(); else void load(e); break;
      case 'review': void load(e, undefined, e.draft); break;
      case 'restore': e.comparing = false; e.type(e.note!.text); focus(); break;
      case 'keep': e.comparing = false; void e.flush(); focus(); break;
      case 'copy': void copyDraft(button); break;
      case 'park': void close(true, 'park'); break;
      case 'discard': void close(true, 'discard'); break;
    }
  };
  window.addEventListener('blur', () => { if (editor?.dirty && !editor.error) void editor.flush(); });
  return {
    get active() { return !!editor; },
    view(next: ProjectQuery | null, data: Page) {
      if (page === data && !!next === !!query) return;
      query = next;
      page = data;
      conversation?.update(query,page);
    },
    open, close, focus,
    reset() { serial++; detach(); void protect(false).catch(() => {}); mode(false); },
  };
}
