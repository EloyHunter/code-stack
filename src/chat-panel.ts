import { invoke } from '@tauri-apps/api/core';
import { ChatSession, agentName, bytes, MAX_MESSAGE } from './chat-model';
import { chatWidth } from './model';
import { conversation, destination, historyView, iconButton, mark } from './chat-view';
import { escapeHtml as esc } from './helpers.mjs';
import { ic } from './icons';
import { createProjectPanel } from './project-panel';
import type { NoteTarget } from './project-note';
import type { Prefs, Row } from './model';

const byId = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const overlay = window.matchMedia('(max-width: 1150px)');

export function createChatPanel(getPrefs: () => Prefs, save: () => void, reloadProfile: () => Promise<void>,
                                savedNote: (target: NoteTarget, filled: boolean) => void) {
  const panel = byId('agent-panel'), toggle = byId<HTMLButtonElement>('agent-toggle'), shade = byId('agent-shade');
  panel.innerHTML = '<div id="chat-resizer" tabindex="0" role="separator" aria-label="Agent panel width" aria-orientation="vertical" aria-controls="agent-panel" aria-valuemin="320" aria-valuemax="560"></div>' +
    '<div id="ordinary-agent"><div class="chat-header"><span class="chat-heading-icon">' + ic('agent') + '</span><h2>Agent chat</h2><div class="chat-actions">' +
    iconButton('history', 'clock', 'Chat history') + iconButton('new', 'plus', 'New chat') + iconButton('close', 'closepanel', 'Close agent chat') + '</div></div>' +
    '<div id="chat-models" class="chat-models" role="group" aria-label="Agent for this chat"></div>' +
    '<div id="chat-model-field" class="chat-model-field"><label for="chat-model">Model</label>' +
    '<select id="chat-model" aria-describedby="chat-model-note"></select>' +
    iconButton('refresh-models', 'restore', 'Refresh models') +
    '<p id="chat-model-note" role="status" hidden></p></div>' +
    '<div id="chat-title" class="chat-title"></div><div id="chat-scroll" class="chat-scroll"></div>' +
    '<div id="chat-alert" class="chat-alert" role="status" hidden></div>' +
    '<footer id="chat-foot"><div id="chat-availability" class="chat-availability" aria-live="polite"></div>' +
    '<div id="chat-attachment" class="chat-attachment" hidden><div class="chat-att-head"><strong>' + ic('layers') +
    '<span id="chat-att-title"></span></strong>' + iconButton('detach','x','Remove workspace overview') +
    '</div><pre id="chat-preview" tabindex="0" aria-label="Exact workspace overview to send"></pre></div>' +
    '<div class="chat-compose"><textarea id="chat-input" rows="2" maxlength="16000" aria-label="Chat message" aria-describedby="chat-destination"></textarea>' +
    '<div class="chat-compose-bar"><button data-chat="attach" id="chat-attach" aria-controls="chat-attachment" title="Preview and attach workspace overview">' +
    ic('layers') + 'Workspace</button><span id="chat-length"></span><button id="chat-send" data-chat="send" class="chat-send"></button></div></div>' +
    '<p id="chat-destination" class="chat-destination"></p></footer></div><div id="project-panel" hidden></div>';
  toggle.innerHTML = ic('agent') + '<span>Agent</span>';
  const input = byId<HTMLTextAreaElement>('chat-input'), scroll = byId('chat-scroll'), send = byId<HTMLButtonElement>('chat-send');
  const attach = byId<HTMLButtonElement>('chat-attach'), resizer = byId('chat-resizer');
  const picker = byId<HTMLSelectElement>('chat-model');
  const refreshModels = panel.querySelector<HTMLButtonElement>('[data-chat="refresh-models"]')!;
  const chat = new ChatSession(invoke, () => getPrefs().org, draw);
  // Keep the Agent draft, history and pending work mounted but separate.
  const ordinary = byId('ordinary-agent'), project = byId('project-panel');
  const notes = createProjectPanel(project, open => {
    if (open && !ordinary.hidden && !panel.hidden) readingTop = scroll.scrollTop;
    ordinary.hidden = open;
    project.hidden = !open;
    panel.hidden = !open && (!getPrefs().agentOpen || overlay.matches);
    panel.setAttribute('aria-label', open ? 'Project note' : 'Agent chat');
    layout();
    if (!open && !panel.hidden) {
      if (!followEnd) scroll.scrollTop = readingTop;
      alignTranscript();
    }
  }, savedNote);
  const slots = new Map<HTMLElement, string>();
  function fill(el: HTMLElement, html: string) {
    if (slots.get(el) === html) return false;
    slots.set(el, html);
    const focused = el.contains(document.activeElement) && document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const action = focused?.dataset.chat, id = focused?.closest<HTMLElement>('[data-id]')?.dataset.id;
    el.innerHTML = html;
    if (action) Array.from(el.querySelectorAll<HTMLButtonElement>('button[data-chat]')).find(b =>
      !b.disabled && b.dataset.chat === action && b.closest<HTMLElement>('[data-id]')?.dataset.id === id)?.focus({preventScroll:true});
    return true;
  }
  function drawModel(locked: boolean) {
    byId('chat-model-field').hidden = chat.browsing;
    const chosen = chat.model;
    const options = chat.models.map(id => '<option value="' + esc(id) + '">' +
      (chat.agent === 'opus' ? 'Opus (latest)' : esc(id)) + '</option>');
    if (chat.agent === 'codex') options.unshift('<option value="">CLI default</option>');
    if (chosen !== null && !chat.modelAvailable) {
      options.unshift('<option disabled value="' + esc(chosen) + '">' + esc(chosen) + ' (unavailable)</option>');
    }
    fill(picker, options.join(''));
    picker.value = chosen ?? '';
    const fixed = chat.agent === 'opus' && chat.modelAvailable;
    picker.classList.toggle('fixed-model', fixed);
    picker.disabled = locked || chat.checking || !!chat.thread?.archived || fixed;
    refreshModels.hidden = chat.agent !== 'codex' || !chat.available || !!chat.thread?.archived;
    refreshModels.disabled = locked || chat.checking;
    const note = byId('chat-model-note');
    const text = !chat.available || chat.checking || !chat.status ? '' :
      !chat.modelAvailable ? 'This saved model is unavailable. Choose a model to send.' :
      chat.agent === 'codex' && !chat.models.length ? 'No Codex model list available. Only the CLI default is listed.' : '';
    note.textContent = text;
    note.hidden = !text;
  }
  function drawComposer() {
    scroll.querySelectorAll<HTMLButtonElement>('[data-chat="suggest"]').forEach(b => b.disabled = !chat.canSuggest);
    send.disabled = chat.pending ? chat.pending.stopping : !chat.canSend;
    send.dataset.chat = chat.pending ? 'stop' : 'send';
    const label = chat.pending ? 'Stop reply' : 'Send to ' + agentName(chat.agent);
    send.setAttribute('aria-label', label);
    send.title = label;
    fill(send, chat.pending ? ic('stop') + 'Stop' : ic('send'));
    const length = bytes(chat.draft);
    const hint = byId('chat-length');
    hint.textContent = length >= 14500 ? length.toLocaleString() + ' / 16,000 B' : '';
    hint.classList.toggle('too-long', length > MAX_MESSAGE);
  }
  let lastConversation = '', wasHistory = false, followEnd = true, readingTop = 0;
  scroll.onscroll = () => {
    if (panel.hidden || chat.browsing || !scroll.clientHeight) return;
    readingTop = scroll.scrollTop;
    followEnd = scroll.scrollHeight - scroll.clientHeight - readingTop <= 2;
  };
  function alignTranscript() {
    if (followEnd && !panel.hidden && !chat.browsing) scroll.scrollTop = scroll.scrollHeight;
  }
  function draw() {
    const name = agentName(chat.agent), locked = !chat.available || !!chat.pending || chat.loading, status = chat.status;
    panel.querySelector('.chat-header h2')!.textContent = chat.side ? 'Side chat' : 'Agent chat';
    panel.querySelectorAll<HTMLButtonElement>('[data-chat="history"],[data-chat="new"]').forEach(b => {
      b.disabled = locked;
      b.hidden = !!chat.side;
    });
    panel.querySelector('[data-chat="history"]')?.setAttribute('aria-pressed', String(chat.browsing));
    const models = byId('chat-models');
    models.hidden = chat.browsing || !!chat.side;
    fill(models, (['codex', 'opus'] as const).map(id =>
      '<button data-chat="' + id + '" aria-pressed="' + (chat.agent === id) + '"' + (locked || chat.thread?.archived ? ' disabled' : '') + '>' +
      mark(id) + agentName(id) + (chat.agent === id ? ic('check', 'model-check') : '') + '</button>').join(''));
    drawModel(locked);
    const title = byId('chat-title');
    title.hidden = !chat.browsing && !chat.thread && !chat.side;
    const stamp = chat.side?.updated ? new Date(chat.side.updated).toLocaleString(undefined, {dateStyle:'medium',timeStyle:'short'}) : '';
    fill(title, chat.side ? '<div class="side-source"><small>' + mark(chat.agent) + (chat.agent === 'opus' ? 'Claude' : 'Codex') +
      (stamp ? ' · ' + esc(stamp) : '') + '</small><h3>' + esc(chat.side.title) + '</h3></div><button class="ctl" data-chat="end-side" title="Discard this side chat and return to Agent"' +
      (locked ? ' disabled' : '') + '>End chat</button>' :
      chat.browsing ? '<h3>Chat history</h3>' + iconButton('back', 'x', 'Return to chat', chat.loading) :
      '<h3 class="ell">' + esc(chat.thread?.title || '') + '</h3>' +
      (chat.thread?.archived ? '<button data-chat="restore" class="ctl">Restore chat</button>' : ''));
    const current = chat.side?.key || chat.thread?.id || '';
    const forceScroll = lastConversation !== current || wasHistory !== chat.browsing;
    if (forceScroll) { followEnd = true; readingTop = 0; }
    fill(scroll, chat.browsing ? historyView(chat) : conversation(chat));
    if (forceScroll && chat.browsing) scroll.scrollTop = 0;
    lastConversation = current;
    wasHistory = chat.browsing;
    const alert = byId('chat-alert');
    alert.hidden = !chat.error; alert.textContent = chat.error;
    byId('chat-foot').hidden = chat.browsing || !!chat.thread?.archived;
    const info = byId('chat-availability');
    info.hidden = chat.available && !chat.checking && status?.state === 'ready';
    const hint = !chat.available ? 'Open Codex or Claude and sign in to a desktop profile, then recheck to use chat.' :
      chat.checking ? 'Checking ' + name + '…' : status?.state === 'signed_out' ? name + ' is signed out. ' + status.hint :
      status?.state === 'unknown' || !status ? 'Recheck ' + name + ' to verify local sign-in before sending.' : status.hint;
    fill(info, info.hidden ? '' : '<span>' + esc(hint) + '</span>' +
      (chat.checking ? '' : '<button data-chat="retry">Recheck</button>' +
        (status?.login ? '<div class="chat-signin"><label>Run in your terminal<input id="chat-login" readonly value="' +
          esc(status.login) + '"></label><button data-chat="copy-login" aria-label="Copy sign-in command">Copy</button></div><small id="chat-copy-status" role="status"></small>' : '')));
    const attachment = byId('chat-attachment');
    attachment.hidden = (!chat.context && !chat.preparing) || !!chat.pending;
    byId('chat-att-title').textContent = chat.preparing ? 'Preparing workspace overview…' : 'Overview for ' + name;
    byId('chat-preview').textContent = chat.context;
    attach.hidden = !!chat.side;
    attach.disabled = locked || !!chat.side;
    attach.setAttribute('aria-pressed', String(!!chat.context || chat.preparing));
    input.readOnly = locked;
    input.placeholder = chat.side ? 'Ask about this thread…' : 'Message ' + name + '…';
    const draft = chat.pending ? '' : chat.draft;
    if (input.value !== draft) input.value = draft;
    byId('chat-destination').textContent = destination(chat);
    drawComposer();
    alignTranscript();
  }
  function size(width: number) {
    panel.style.setProperty('--agent-width', width + 'px');
  }
  function availableWidth() {
    return overlay.matches ? Math.min(560, innerWidth) : chatWidth(innerWidth - byId('side').getBoundingClientRect().width - 570);
  }
  const observedSize = new ResizeObserver(() => {
    if (panel.hidden) return;
    const width = Math.round(panel.getBoundingClientRect().width);
    resizer.setAttribute('aria-valuenow', String(width));
    resizer.setAttribute('aria-valuetext', width + ' pixels');
    resizer.setAttribute('aria-valuemax', String(availableWidth()));
    alignTranscript();
  });
  observedSize.observe(panel);
  observedSize.observe(scroll);
  function layout() {
    const visible = !panel.hidden, modal = visible && overlay.matches;
    document.body.classList.toggle('chat-open', visible);
    shade.hidden = !modal;
    panel.setAttribute('role', modal ? 'dialog' : 'complementary');
    if (modal) panel.setAttribute('aria-modal', 'true'); else panel.removeAttribute('aria-modal');
    document.querySelector('main')!.inert = modal;
    byId('side').inert = modal;
    toggle.setAttribute('aria-expanded', String(visible));
    toggle.title = notes.active ? 'Return to Agent' : visible ? 'Close agent chat' : 'Open agent chat';
    toggle.setAttribute('aria-label', toggle.title);
  }
  function show(visible: boolean, focus = true, persist = true) {
    if (!visible && !panel.hidden && !chat.browsing) readingTop = scroll.scrollTop;
    panel.hidden = !visible;
    if (persist) { getPrefs().agentOpen = visible; save(); }
    layout();
    if (visible) {
      document.body.classList.remove('show');
      if (!chat.browsing && !followEnd) scroll.scrollTop = readingTop;
      alignTranscript();
      void chat.refreshAgents();
      if (focus || overlay.matches) focusPanel();
    } else if (focus) toggle.focus({preventScroll:true});
  }
  function focusPanel() {
    if (notes.active) { notes.focus(); return; }
    if (!byId('chat-foot').hidden) input.focus({preventScroll:true});
    else panel.querySelector<HTMLButtonElement>('[data-chat="history"]')?.focus();
  }
  async function historyAction(button: HTMLElement, work: () => Promise<void>) {
    const scope = chat.scope, focused = document.activeElement === button;
    const row = button.closest('[data-id]');
    const index = Array.from(scroll.querySelectorAll('[data-id]')).findIndex(el => el === row);
    await work();
    if (!focused || panel.hidden || byId('workspace').inert || chat.scope !== scope || !chat.available ||
        (document.activeElement !== document.body && document.activeElement !== button)) return;
    if (chat.browsing) {
      const rows = Array.from(scroll.querySelectorAll<HTMLButtonElement>('[data-chat="open"]'));
      const target = (index >= 0 && rows[Math.min(index, rows.length - 1)]) || scroll.querySelector<HTMLElement>('[aria-pressed="true"]');
      target?.focus();
    } else if (chat.thread?.archived) panel.querySelector<HTMLElement>('[data-chat="restore"]')?.focus();
    else focusPanel();
  }
  async function copyLogin() {
    const field = byId<HTMLInputElement>('chat-login'), status = byId('chat-copy-status');
    try {
      await navigator.clipboard.writeText(field.value);
      if (status.isConnected) status.textContent = 'Command copied.';
    } catch {
      if (!field.isConnected || panel.hidden) return;
      field.focus(); field.select();
      status.textContent = 'Command selected. Use Copy to copy it.';
    }
  }
  function setWidth(width: number) {
    getPrefs().agentWidth = Math.min(availableWidth(), chatWidth(width));
    size(getPrefs().agentWidth);
  }
  toggle.onclick = async () => {
    if (!notes.active) show(panel.hidden);
    else if (await notes.close(false)) show(true);
  };
  shade.onclick = () => { if (notes.active) void notes.close(); else show(false); };
  overlay.addEventListener('change', () => {
    layout();
    if (overlay.matches && !panel.hidden && !byId('workspace').inert) focusPanel();
  });
  let drag: {id: number; start: number; width: number} | null = null;
  resizer.onpointerdown = e => {
    if (e.button || drag) return;
    e.preventDefault();
    drag = {id:e.pointerId, start:e.clientX, width:panel.getBoundingClientRect().width};
    resizer.focus(); resizer.setPointerCapture(e.pointerId);
  };
  resizer.onpointermove = e => { if (drag?.id === e.pointerId) setWidth(drag.width + drag.start - e.clientX); };
  resizer.onlostpointercapture = () => { if (drag) { drag = null; save(); } };
  resizer.onkeydown = e => {
    if (!['ArrowLeft','ArrowRight','Home','End'].includes(e.key)) return;
    e.preventDefault();
    setWidth(e.key === 'Home' ? 320 : e.key === 'End' ? 560 : panel.getBoundingClientRect().width + (e.key === 'ArrowLeft' ? 16 : -16));
    save();
  };
  picker.onchange = () => {
    if (panel.hidden || byId('workspace').inert || picker.disabled) return;
    if (!chat.selectModel(picker.value || null)) return;
    if (chat.agent === 'codex') getPrefs().agentModels.codex = chat.model;
    else getPrefs().agentModels.opus = 'opus';
    save();
  };
  input.oninput = () => { chat.draft = input.value; drawComposer(); };
  input.onkeydown = e => {
    if (!panel.hidden && !byId('workspace').inert && e.key === 'Enter' && !e.isComposing && !e.shiftKey && !e.altKey && !e.repeat) {
      e.preventDefault(); void chat.send();
    }
  };
  panel.onclick = e => {
    const target = e.target instanceof Element ? e.target : null;
    if (target?.id === 'chat-login') { (target as HTMLInputElement).select(); return; }
    const button = target?.closest<HTMLButtonElement>('button[data-chat]');
    if (panel.hidden || byId('workspace').inert || !button || button.disabled) return;
    const action = button.dataset.chat, id = button.closest<HTMLElement>('[data-id]')?.dataset.id;
    switch (action) {
      case 'close': show(false); break;
      case 'end-side': chat.endSide(); focusPanel(); break;
      case 'new': chat.newThread(); focusPanel(); break;
      case 'history': if (chat.browsing) chat.closeHistory(); else void historyAction(button, () => chat.list()); break;
      case 'back': chat.closeHistory(); focusPanel(); break;
      case 'list-0': case 'list-1': void historyAction(button, () => chat.list(action === 'list-1')); break;
      case 'open': if (id) void historyAction(button, () => chat.open(id)); break;
      case 'archive': if (id) void historyAction(button, () => chat.archive(id, !chat.archived)); break;
      case 'restore': {
        const thread = chat.thread;
        if (thread) void historyAction(button, () => chat.archive(thread.id, false));
        break;
      }
      case 'codex': case 'opus': chat.select(action); break;
      case 'refresh-models': void chat.refreshAgents(); break;
      case 'retry': if (!chat.available) void reloadProfile(); else void chat.refreshAgents(); break;
      case 'copy-login': void copyLogin(); break;
      case 'attach': if (chat.context || chat.preparing) chat.detach(); else void chat.attach(); break;
      case 'detach': chat.detach(); attach.focus(); break;
      case 'send': void chat.send(); break;
      case 'stop': void chat.stop(); break;
      case 'suggest': void chat.suggest(Number(button.dataset.index)); input.focus(); break;
    }
  };
  panel.onkeydown = e => {
    if (e.key !== 'Tab' || !overlay.matches) return;
    const nodes = Array.from(panel.querySelectorAll<HTMLElement>('button:not(:disabled), select:not(:disabled), textarea, input, [tabindex="0"]')).filter(n => n.offsetWidth);
    if (e.shiftKey && e.target === nodes[0]) { e.preventDefault(); nodes.at(-1)?.focus(); }
    else if (!e.shiftKey && e.target === nodes.at(-1)) { e.preventDefault(); nodes[0]?.focus(); }
  };
  return {
    notes,
    load(scope: string, standalone = false, available = true) {
      notes.reset();
      followEnd = true; readingTop = 0;
      chat.reset(scope, available, getPrefs().agentModels);
      toggle.disabled = !scope;
      size(getPrefs().agentWidth);
      show(!!scope && getPrefs().agentOpen && !standalone, false, false);
    },
    setAvailable(available: boolean) {
      if (available === chat.available) return;
      chat.reset(chat.scope, available, getPrefs().agentModels);
      if (!panel.hidden && !notes.active) void chat.refreshAgents();
    },
    focus() { if (!panel.hidden && !notes.active) void chat.refreshAgents(); },
    startSide(scope:string, row:Row) {
      const issue = chat.startSide(scope,row);
      if (!issue || chat.side || chat.pending) show(true);
      return issue;
    },
    invalidateContext() { chat.invalidateContext(); },
    escape(target: EventTarget | null) {
      if (panel.hidden || !(overlay.matches || target instanceof Node && panel.contains(target))) return false;
      if (notes.active) void notes.close(); else show(false);
      return true;
    },
    async focusSearch() {
      if (!panel.hidden && overlay.matches) {
        if (notes.active) return notes.close(false);
        show(false, false);
      }
      return true;
    }
  };
}
