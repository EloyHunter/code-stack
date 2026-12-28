import { invoke } from '@tauri-apps/api/core';
import { bytes, MAX_MESSAGE } from './chat-model';
import { escapeHtml as esc } from './helpers.mjs';
import { mapModel } from './map';
import { providerName } from './model';
import { ProjectDiscussion } from './project-discussion';
import type { ProjectQuery } from './project-discussion';
import type { NoteEditor } from './project-note';
import type { Page } from './model';

export function projectConversation(host: HTMLElement, editor: NoteEditor, name: string) {
  host.innerHTML = '<div class="flex"><h3 class="ell">Ask about ' + esc(name) + '</h3>' +
    '<select id="project-agent" class="spacer" aria-label="Project discussion provider">' +
    '<option value="codex">Codex · default</option><option value="opus">Claude · Opus</option></select></div>' +
    '<p id="project-scope"></p><details id="project-threads"><summary id="project-coverage"></summary>' +
    '<p id="project-filters"></p><p>Titles show activity only. No conversation bodies are read. ' +
    'You can add a partial summary from an excerpt you supply.</p>' +
    '<div id="project-extract"><label>Matching conversation<select id="project-match"></select></label>' +
    '<p id="project-match-info"></p><textarea rows="3" aria-label="Local conversation excerpt" id="project-raw" ' +
    'autocomplete="off" spellcheck="false" placeholder="Paste a few sentences, including an outcome…"></textarea>' +
    '<button class="ctl" id="project-summarize">Extract locally</button>' +
    '<p>Only selected sentences can be attached. They may contain private information and are not verified. ' +
    'Changing summaries clears prior discussion.</p><pre id="project-summary"></pre>' +
    '<button class="ctl" id="project-include">Include summary</button> ' +
    '<button class="ctl" id="project-remove">Remove summary</button></div></details>' +
    '<div id="project-history"></div>' +
    '<section id="project-change" aria-labelledby="project-change-title" hidden>' +
    '<details id="project-compare"><summary id="project-change-title"></summary>' +
    '<span id="project-before-label"></span><pre tabindex="0" id="project-before" aria-labelledby="project-before-label"></pre>' +
    '<span id="project-after-label"></span><pre tabindex="0" id="project-after" aria-labelledby="project-after-label"></pre>' +
    '</details><p role="status" id="project-change-info"></p>' +
    '<button id="project-apply" class="ctl" aria-describedby="project-change-info"></button>' +
    '<button id="project-discard" class="text"></button></section>' +
    '<button class="text" id="project-clear">Clear discussion</button>' +
    '<div id="project-issue" role="status"></div><button class="text" id="project-refresh">Refresh preview</button>' +
    '<button class="text" id="project-reload">Reload saved note</button>' +
    '<textarea id="project-question" rows="2" aria-label="Project question" placeholder="What should I check next?"></textarea>' +
    '<details id="project-review"><summary id="project-size"></summary>' +
    '<pre id="project-prompt" tabindex="0" aria-label="Exact project request"></pre>' +
    '<label><input type="checkbox" id="project-confirm"> I reviewed this request</label></details>' +
    '<div class="flex"><p id="project-cost"></p><button id="project-send" class="chat-send">Send</button></div>';
  const get = <T extends HTMLElement = HTMLElement>(id: string) => host.querySelector<T>('#project-'+id)!;
  const agent = get<HTMLSelectElement>('agent'), match = get<HTMLSelectElement>('match');
  const raw = get<HTMLTextAreaElement>('raw'), question = get<HTMLTextAreaElement>('question');
  const review = get<HTMLInputElement>('confirm'), send = get<HTMLButtonElement>('send');
  const session = new ProjectDiscussion(editor,invoke,draw);
  let shown = '', filters = '', lastScope = '', history = '', lastPreview = session.preview;
  const apply = get<HTMLButtonElement>('apply'), discard = get<HTMLButtonElement>('discard');
  const compare = get<HTMLDetailsElement>('compare');
  let previous = session.noteChange;
  function drawRevision() {
    const change = session.noteChange;
    get('change').hidden = !change;
    if (previous !== change) {
      previous = change;
      const version = (id:string, label:string, text='') => {
        const n = bytes(text);
        get(id+'-label').textContent = label + (n?' · ' + n.toLocaleString() + (n===1?' byte':' bytes'):' · Blank');
        get(id).textContent = text;
      };
      version('before',change?.undo?'Applied':'Original',change?.base.text);
      version('after',change?.undo?'Restore':'Proposed',change?.text);
      compare.open = !!change && !change.undo;
    }
    if (!change) return;
    const undo = change.undo;
    get('change-title').textContent = undo ? 'Note updated · Compare versions' : 'Proposed note update';
    const conflict = session.staleNote || !editor.canReplace(change.base);
    get('change-info').textContent = session.writing ? 'Saving…' :
      editor.needsCheck ? 'Check the saved note above to confirm this change.' :
      conflict ? 'The note changed. Compare the versions and copy any changes into your note.' :
      !change.text ? (undo?'Undo restores a blank note.':'Apply clears this note.') :
      undo ? 'Undo restores the previous note.' : 'Apply replaces the entire note. Apply or discard before sending again.';
    apply.textContent = undo ? 'Undo' : 'Apply';
    apply.disabled = !session.canReplace;
    discard.textContent = undo ? 'Dismiss' : 'Discard';
    discard.disabled = session.writing || !!session.pending || editor.needsCheck;
  }
  function resetExcerpt() {
    raw.value = '';
    session.candidate = undefined;
  }
  function draw() {
    const p = session.preview, running = !!session.pending, wait = session.loading || running || session.writing;
    const scope = p?.scope ?? '';
    if (scope !== lastScope) {
      resetExcerpt();
      lastScope = scope;
      get<HTMLDetailsElement>('review').open = false;
    }
    const n = p?.total ?? 0, evidence = p ? session.evidence.size : 0;
    agent.value = session.agent;
    agent.disabled = running || session.writing;
    const noteIncluded = p && !p.blocked && !wait && !editor.saving && !editor.dirty && !session.staleNote;
    get('scope').textContent = p ? p.bounds + ' · ' + n + (n===1?' match':' matches') + ' · ' + shown +
      (noteIncluded?' · Note included':'') :
      session.error ? 'Preview unavailable' : 'Preparing local preview…';
    get('coverage').textContent = 'Thread details · ' + evidence + ' of ' + n + ' with summaries';
    get('filters').textContent = filters + (p?.withheld ? ' · ' + p.withheld +
      (p.withheld===1?' title':' titles') + ' withheld for privacy' : '');
    get('extract').hidden = !n;
    if (lastPreview !== p) {
      const selected = match.value;
      match.innerHTML = (p?.threads ?? []).map((t,i)=>'<option value="' + esc(t.handle) + '">' +
        (session.evidence.has(t.handle)?'✓ ':'') + (i+1) + '. ' + esc(t.title) + '</option>').join('');
      if (p?.threads.some(t=>t.handle===selected)) match.value = selected;
      lastPreview = p;
    }
    const chosen = p?.threads[match.selectedIndex];
    get('match-info').textContent = chosen ? [providerName(chosen.provider),new Date(chosen.updated).toLocaleString(),
      session.evidence.has(chosen.handle)?'Partial summary included':'No summary'].join(' · ') : '';
    const included = session.evidence.get(match.value);
    const proposed = session.candidate?.handle === match.value ? session.candidate.text : '';
    get('summary').textContent = proposed || included || '';
    get('summary').hidden = !proposed && !included;
    get('include').hidden = !proposed;
    get('remove').hidden = !included;
    match.disabled = raw.disabled = wait || editor.needsCheck;
    for (const id of ['include','remove','summarize']) get<HTMLButtonElement>(id).disabled = wait || editor.needsCheck;
    const transcript = session.history.map(m=>'<p class="project-question-text">' + esc(m.question) +
      '</p><p>' + esc(m.answer) + '</p>' +
      (m.localOnly?'<small>This exchange stays here and is excluded from later requests.</small>':'')).join('');
    if (history !== transcript) {
      history = transcript;
      const thread = get('history');
      thread.innerHTML = history;
      thread.scrollTop = thread.scrollHeight;
    }
    drawRevision();
    get('clear').hidden = !history || wait || editor.needsCheck;
    get('refresh').hidden = wait || !session.query;
    get('reload').hidden = !session.staleNote || wait || editor.dirty || editor.saving;
    const problem = p?.blocked ? 'Nothing will be sent. ' + p.metadataBytes.toLocaleString() +
      ' / 24,000 context bytes, ' + p.historyBytes.toLocaleString() + ' / 32,000 history bytes, ' +
      session.history.length + ' / 6 exchanges. Narrow filters, remove summaries, shorten the note or clear discussion.' :
      session.staleNote && !wait && !editor.saving && !editor.dirty ? 'Saved note changed. Reload it before sending.' :
      bytes(session.draft)>MAX_MESSAGE ? 'Shorten your question to 16,000 UTF-8 bytes.' : '';
    get('issue').textContent = [session.error,problem].filter(Boolean).join(' ');
    question.disabled = running || !p;
    const draft = p ? session.draft : '';
    if (question.value !== draft) question.value = draft;
    get('review').hidden = !p || p.blocked || session.loading || !!session.proposal || editor.needsCheck;
    get('size').textContent = (editor.dirty || editor.saving ? 'Saving note…' : 'Review exact request · ' +
      bytes(session.prompt).toLocaleString() + ' bytes');
    get('prompt').textContent = session.prompt;
    review.disabled = !session.ready;
    review.checked = session.canSend;
    get('cost').textContent = running ? 'Waiting for reply…' :
      (session.agent==='opus'?'Claude Opus':'Codex') + ' processes this request remotely using your CLI account and quota. ' +
      'Provider retention rules apply.';
    send.textContent = running ? 'Stop' : 'Send';
    send.disabled = !running && !session.canSend;
  }
  agent.onchange = () => { if (session.query) void session.open(session.query,agent.value==='opus'?'opus':'codex'); };
  match.onchange = () => { resetExcerpt(); draw(); };
  raw.oninput = () => { session.candidate = undefined; draw(); };
  get('summarize').onclick = () => {
    session.summarize(match.value,raw.value);
    if (session.candidate) raw.value = '';
  };
  get('include').onclick = () => void session.include(match.value,true);
  get('remove').onclick = () => { resetExcerpt(); void session.include(match.value,false); };
  get('clear').onclick = () => { session.clearHistory(); void session.refresh(); };
  apply.onclick = () => { if (session.noteChange?.undo) void session.undo(); else void session.apply(); };
  discard.onclick = () => { session.discard(); question.focus(); };
  get('refresh').onclick = () => void session.refresh();
  get('reload').onclick = () => { if (!editor.dirty) void editor.load(); };
  question.oninput = () => { session.draft = question.value; };
  review.onchange = () => void session.review(review.checked);
  send.onclick = () => { if (session.pending) session.stop(); else void session.send(); };

  return {
    update(query: ProjectQuery | null, page: Page) {
      if (!query) { session.invalidate(); return; }
      const map = query.mode==='map';
      const keys = (key:string) => query.byApp ? key===editor.target.key : page.notes[key]===editor.target.membership;
      const visible = map ? Array.from(mapModel(page).nodes.values(),n=>n.row) :
        page.results.length ? page.results : page.projects.flatMap(p=>p.threads);
      const count = visible.filter(r=>keys(r.projectKey)).length;
      shown = map ? count + (count===1?' circle':' circles') + ' drawn (including faded)' :
        count + (count===1?' row':' rows') + ' loaded';
      filters = [map?'Map':query.mode==='search'?'Threads':query.mode,providerName(query.provider),
        query.mode==='archive'?'Archived':'Active', query.mode==='hidden'?'Hidden':'Visible',query.byApp?'By app':'',
        query.text && 'Search “'+query.text+'”', query.section, query.tag && '#'+query.tag,
        query.project && 'Project filter ' + (page.choices.find(c=>c.key===query.project)?.name.split(' · ')[0] ?? 'unavailable')].filter(Boolean).join(' · ');
      void session.open(query);
    },
    noteChanged() { session.noteChanged(); },
    recheck() { return session.recheck(); },
    dispose() { session.dispose(); host.replaceChildren(); },
  };
}
