import { escapeHtml as esc, relativeAge } from './helpers.mjs';
import { listen } from '@tauri-apps/api/event';
import { ic, symbol } from './icons';
import { providerName } from './model';
import type { Prefs, Row } from './model';
import { activityLabel } from './map-activity';
import { action, attr, mac } from './render';
import { BriefDraft, related, sections, summaryText, type Selection } from './brief-model';
import './brief.css';

interface Ports {
  invoke: typeof import('@tauri-apps/api/core').invoke;
  prefs: () => Prefs;
  persist: () => Promise<void>;
  notice: (message:string) => void;
  select: (key:string) => void;
  close: () => void;
}

const icon = (paths:string) => '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round" aria-hidden="true">'+paths+'</svg>';
const eye = icon('<path d="M2 12q10-14 20 0-10 14-20 0Z"/><circle cx="12" cy="12" r="3"/>');
const book = icon('<path d="M12 6Q8 3 2.5 5v14Q8 17 12 20q4-3 9.5-1V5Q16 3 12 6v14"/>');
const copy = icon('<rect x="8" y="8" width="12.5" height="13" rx="2.5"/><path d="M15 5q0-2-2-2H5q-2 0-2 2v8q0 2 2 2"/>');
const handover = icon('<path d="M4 8h16l-4-4M20 16H4l4 4"/>');
const more = icon('<path d="M5 12h.1m6.9 0h.1m6.9 0h.1" stroke-width="3"/>');
const title = (row:Row) => row.title || 'Untitled conversation';
const button = (name:string, label:string, style='brief-link', extra='') =>
  '<button class="'+style+'" data-brief="'+name+'"'+extra+'>'+label+'</button>';
const meta = (row:Row) => [providerName(row.provider),row.branch,
  row.updated && new Date(row.updated).toLocaleString()].filter(Boolean).join(' · ');

function detail(session: BriefDraft) {
  const {row} = session.value;
  const {key,projectKey} = row;
  return `<div id="brief-details">
    <section class="brief-block brief-lead">
      <p id="brief-state"></p>
      <h2 id="brief-title"></h2>
      <div class="brief-meta">${ic('folder')}<span id="brief-project"></span></div>
      <div class="brief-meta">${ic('branch')}<code id="brief-branch"></code></div>
      <div class="brief-line brief-primary">
        <button class="ctl brief-solid"${action('open',key)}>Open in ${providerName(row.provider)}${ic('insert')}</button>
        ${button('compose',handover+'Handover','ctl')}
      </div>
      <div class="brief-tools">
        <button${action('edit-flag',key)}>${ic('flag')}<span></span></button>
        <button id="brief-watch"${action('map-watch',key)}>${eye}<span></span></button>
        <button${action('map-chat',key)}>${ic('bubble')}Side chat</button>
        <button class="square spacer"${action('thread-options',key)+attr('Conversation options')}>${more}</button>
      </div>
      <p id="brief-comment" hidden></p>
    </section>
    ${session.group ? `<section class="brief-block">
      <button class="project-note-button"${action('project-note',projectKey)} data-origin="${esc(key)}">
        ${ic('note')}Project note<span class="spacer"></span>${ic('right')}
      </button>
      <div class="brief-line brief-factory">
        ${book}<strong>Knowledge Factory</strong>
        ${button('configure',session.hub?'Manage':'Connect','brief-link spacer',' aria-expanded="false"')}
      </div>
      <div id="brief-settings" hidden></div>
      ${session.hub ? `<div class="brief-line brief-hub">
        <span class="ell" title="${esc(session.hub)}">${esc(session.hub)}</span>
        ${button('read','Read summary','brief-link spacer')}
      </div><div id="brief-summary" aria-live="polite"></div>` :
        '<p class="brief-hint">Link a project hub to read its summary and waiting items here.</p>'}
    </section>` : ''}
    <section class="brief-block" id="brief-related"></section>
  </div>`;
}

function settings(session: BriefDraft, hasDraft:boolean) {
  return `<label for="brief-root">Vault folder</label>
    <div class="brief-line">
      <input id="brief-root" type="text" placeholder="Absolute folder path" autocomplete="off" spellcheck="false" value="${esc(session.root)}">
      ${button('find','Find hubs','ctl')}
    </div>
    <p id="brief-drop" class="brief-hint" hidden>Drop a folder here or type its path. Choose Find hubs to read it.</p>
    <p class="brief-hint">Read only. ${session.root?'Switching folders or disconnecting removes all hub links in this profile.':'Use the folder containing Projects and Factory.'}
      ${hasDraft?'Changing the link clears your temporary handover.':''}</p>
    <p id="brief-find-result" role="status"></p>
    <div id="brief-chooser" hidden>
      <label for="brief-hubs">Project hub</label>
      <div class="brief-line"><select id="brief-hubs"></select>${button('link','Link hub','ctl brief-solid',' disabled')}</div>
    </div>
    <div class="brief-line">
      ${session.hub ? button('unlink','Unlink project') : ''}
      ${session.root ? button('disconnect','Disconnect all','brief-link spacer') : ''}
    </div>`;
}

function choices(session: BriefDraft) {
  const {row,flags} = session.value;
  const option = (id:string,label:string) =>
    '<label class="brief-option"><input id="brief-'+id+'" type="checkbox">'+esc(label)+'</label>';
  return `<div id="brief-choices">
    <section class="brief-block">
      <p class="brief-hint">Includes the project, title, app, branch and date when available.</p>
      <label for="brief-next">Next step</label>
      <textarea id="brief-next" rows="3" placeholder="What should the next agent do first?"></textarea>
      <label for="brief-verified">What you checked <span>Optional</span></label>
      <textarea id="brief-verified" rows="2" placeholder="A test, gate result or commit you verified"></textarea>
      <p class="brief-hint">Esc returns to Details. Closing details or switching conversations clears this draft.</p>
    </section>
    ${session.group || flags[row.key]!==undefined ? `<section class="brief-block">
      <h3>Include private context</h3>
      ${session.group ? option('note','Saved project note') : ''}
      ${session.hub ? option('vault','Knowledge Factory · '+session.hub) : ''}
      ${flags[row.key]!==undefined ? option('flag','Flag and comment') : ''}
      <p class="brief-hint">Review selected text for private details before copying.</p>
    </section>` : ''}
    <section class="brief-block" id="brief-add"></section>
    <div class="brief-footer">
      <p role="status" id="brief-error"></p>
      ${button('review','Review Markdown'+ic('right'),'ctl brief-solid')}
    </div>
  </div>
  <div id="brief-review" hidden>
    <label for="brief-markdown">Edit Markdown</label>
    <p class="brief-hint">Copy uses exactly the text below. Nothing is sent.</p>
    <textarea id="brief-markdown" autocorrect="off" autocapitalize="off" spellcheck="false"></textarea>
    <p id="brief-feedback" role="status"></p>
    <div class="brief-line">
      ${button('change','Change sources','ctl')}
      ${button('copy',copy+'Copy','ctl brief-solid')}
    </div>
  </div>`;
}

export function createBrief(root: HTMLElement, ports: Ports) {
  root.setAttribute('aria-label','Conversation details');
  const get = <T extends HTMLElement=HTMLElement>(selector:string) => root.querySelector<T>(selector)!;
  const control = (name:string) => get<HTMLButtonElement>('[data-brief="'+name+'"]');
  const input = (name:string) => get<HTMLInputElement>('#brief-'+name);
  const area = (name:string) => get<HTMLTextAreaElement>('#brief-'+name);
  let session: BriefDraft | undefined;
  const selectedKeys = new Set<string>();
  let links: ReturnType<typeof related> = [];
  let items: typeof links = [];
  let lookup = 0, reviewing = false;
  let generated = '';
  let canDrop = false;

  // The main webview owns this listener for its lifetime. Finder can be frontmost during a drop,
  // so require DOM focus on the field and check the physical drop location against the open panel.
  type Drop = {paths:string[]; position:{x:number;y:number}};
  function showDropHint() {
    const hint = get('#brief-drop');
    if (hint) hint.hidden = !canDrop;
  }
  if (mac) void listen<Drop>('tauri://drag-drop',({payload})=>{
    const field = input('root');
    if (!field || !session || !session.matches(session.value,ports.prefs().factory) || document.hidden ||
        document.activeElement!==field || field.closest('[hidden],[inert],.overlay') ||
        document.querySelector('dialog[open],#menu:not([hidden]),#agent-shade:not([hidden]),#launcher:not([hidden])')) return;
    const {paths,position} = payload ?? {};
    if (!Array.isArray(paths) || paths.length!==1 || typeof paths[0]!=='string' ||
        !paths[0].startsWith('/') || /[\0\r\n]/.test(paths[0]) ||
        !Number.isFinite(position?.x) || !Number.isFinite(position?.y)) return;
    const hit = document.elementFromPoint(position.x/devicePixelRatio,position.y/devicePixelRatio);
    if (!get('#brief-settings').contains(hit)) return;
    field.value = paths[0];
    field.dispatchEvent(new Event('input',{bubbles:true}));
  },{target:'main'}).then(()=>{canDrop=true; showDropHint();}).catch(()=>{ /* Typing still works. */ });

  function reset() {
    session?.dispose();
    session = undefined;
    lookup++;
    selectedKeys.clear();
    links = items = [];
    reviewing = false;
    generated = '';
    root.replaceChildren();
  }

  function update(value: Selection|null) {
    if (!value) return reset();
    const factory = ports.prefs().factory;
    const fresh = !session?.matches(value,factory);
    const refresh = fresh || session?.value.page !== value.page || session?.value.row !== value.row;
    const {row,flags,watches,activity,page} = value;
    if (fresh || !session) {
      reset();
      session = new BriefDraft(value,factory,ports.invoke);
      root.innerHTML = `<div class="brief-top">
        ${symbol(row.provider)}<strong>${providerName(row.provider)}</strong>
        <span id="brief-time"></span>
        ${button('close',ic('x'),'square spacer',attr('Close details'))}
      </div>
      ${detail(session)}
      <div id="brief-compose" hidden>
        <div class="brief-line">${button('back',ic('right')+'Details')}<h2>Handover</h2></div>
        <p id="brief-subject" class="ell"></p>
        <div id="brief-body"></div>
      </div>`;
      root.scrollTop = 0;
    }
    session.value = value;
    const time = get('#brief-time');
    time.textContent = relativeAge(row.updated);
    time.title = new Date(row.updated).toLocaleString();
    const state = get('#brief-state');
    state.textContent = row.archived ? 'Archived' : activityLabel(activity[row.key]);
    state.dataset.signal = row.archived ? 'unknown' : activity[row.key]?.state || 'unknown';
    const flag = get('[data-action="edit-flag"]'), watch = get('#brief-watch');
    const flagged = flags[row.key]!==undefined, watched = watches.some(item=>item.key===row.key);
    flag.classList.toggle('active',flagged);
    flag.querySelector('span')!.textContent = flagged?'Edit flag':'Flag';
    watch.setAttribute('aria-pressed',String(watched));
    watch.dataset.action = watched?'map-unwatch':'map-watch';
    watch.querySelector('span')!.textContent = watched?'Watching':'Watch';
    get('#brief-comment').hidden = !flags[row.key];
    get('#brief-comment').textContent = flags[row.key] || '';
    if (session.group) {
      const note = get('.project-note-button'), saved = page.noted.includes(session.group);
      note.classList.toggle('saved',saved);
      note.querySelector('span')!.textContent = saved?'Saved':'Add';
    }
    if (!refresh) return;
    get('#brief-title').textContent = get('#brief-subject').textContent = title(row);
    get('#brief-project').textContent = row.project || 'Unfiled';
    get('#brief-branch').textContent = row.branch || 'No branch recorded';
    get('[data-action="map-chat"]').hidden = row.archived;
    links = related(value,true);
    items = related(value);
    list(false);
    if (get('#brief-add')) list(true);
  }

  function list(picker:boolean) {
    const box = get(picker?'#brief-add':'#brief-related');
    const candidates = picker?items:links;
    if (!box.childElementCount) box.innerHTML = `<h3>${picker?'Include conversations':'Related work'} <span></span></h3>
      <input type="search" placeholder="Filter titles or branches" aria-label="Filter related conversations">
      <div class="brief-rows"></div>`;
    box.hidden = !candidates.length;
    const search = box.querySelector('input')!, rows = box.querySelector<HTMLElement>('.brief-rows')!;
    const count = box.querySelector('h3 span')!;
    search.hidden = candidates.length<=8 && !search.value && search!==document.activeElement;
    count.textContent = picker && selectedKeys.size ? selectedKeys.size+' selected' : String(candidates.length);
    let limit = Number(rows.dataset.limit) || 40;
    function paint() {
      const filter = search.value.trim().toLowerCase();
      const matches = filter ? candidates.filter(({row})=>(title(row)+' '+meta(row)).toLowerCase().includes(filter)) : candidates;
      const focused = document.activeElement;
      const top = rows.scrollTop;
      const next = matches.slice(0,limit).map(({row,reason})=>{
        const other = row.projectKey!==session?.value.row.projectKey;
        const relation = reason || 'Same project';
        const hint = [relation,row.branch,other && row.project].filter(Boolean).join(' · ');
        const info = [title(row),relation,other && row.project,meta(row)].filter(Boolean).join(' · ');
        const body = symbol(row.provider)+`<span><span class="ell">${esc(title(row))}</span>
          <small><span class="ell">${esc(hint)}</span><time>${relativeAge(row.updated,Date.now(),true)}</time></small></span>`;
        return picker ? `<label title="${esc(info)}"><input type="checkbox" aria-label="${esc(info)}" value="${esc(row.key)}" ${selectedKeys.has(row.key)?'checked':''}>${body}</label>` :
          `<button data-brief="select" data-key="${esc(row.key)}"${attr(info)}>${body}${ic('right')}</button>`;
      }).join('') || '<p class="brief-hint">No matches</p>';
      rows.dataset.limit = String(limit);
      rows.innerHTML = next;
      if (matches.length>limit) {
        rows.insertAdjacentHTML('beforeend',button('more','Show more'));
        rows.querySelector<HTMLButtonElement>('[data-brief="more"]')!.onclick = ()=>{
          const at = limit;
          limit += 40;
          paint();
          rows.querySelectorAll<HTMLElement>('button,input')[at]?.focus();
        };
      }
      if (focused instanceof HTMLElement && !focused.isConnected) {
        const key = focused instanceof HTMLInputElement ? focused.value : focused.dataset.key;
        const replacement = [...rows.querySelectorAll<HTMLInputElement|HTMLButtonElement>('button,input')]
          .find(item=>item.dataset.key===key || item.value===key);
        replacement?.focus({preventScroll:true});
      }
      rows.scrollTop = top;
    }
    search.oninput = ()=>{limit=40; paint(); rows.scrollTop=0;};
    rows.onchange = event=>{
      const target = event.target as HTMLInputElement;
      if (target.checked) selectedKeys.add(target.value); else selectedKeys.delete(target.value);
      count.textContent = selectedKeys.size+' selected';
    };
    paint();
  }

  function configure(current: BriefDraft) {
    lookup++;
    const box = get('#brief-settings');
    box.hidden = !box.hidden;
    control('configure').setAttribute('aria-expanded',String(!box.hidden));
    box.innerHTML = box.hidden ? '' : settings(current,!!area('next'));
    if (box.hidden) return;
    showDropHint();
    const path = input('root');
    path.oninput = ()=>{
      lookup++;
      get('#brief-find-result').textContent = '';
      get('#brief-chooser').hidden = true;
      control('find').disabled = false;
      control('link').disabled = true;
    };
    path.onkeydown = event=>{if (event.key==='Enter' && !event.isComposing) control('find').click();};
    get('#brief-hubs').onchange = ()=>{control('link').disabled = !input('hubs').value;};
    path.focus();
  }

  async function find(current: BriefDraft) {
    const id = ++lookup, path = input('root').value;
    const result = get('#brief-find-result'), picker = get<HTMLSelectElement>('#brief-hubs');
    get('#brief-chooser').hidden = true;
    control('link').disabled = true;
    if (!/^(?:\/|[a-z]:[\\/])/i.test(path)) {
      result.textContent = 'Enter the full path to your vault folder.';
      return;
    }
    control('find').disabled = true;
    result.textContent = 'Finding project hubs…';
    try {
      const hubs = await ports.invoke<string[]>('vault_hubs',{scope:current.value.page.scope,root:path});
      if (lookup!==id) return;
      result.textContent = hubs.length?'':'No project hubs found.';
      if (!hubs.length) return;
      picker.replaceChildren(new Option('Choose a project…',''),...hubs.map(hub=>new Option(hub,hub)));
      get('#brief-chooser').hidden = false;
      if (document.activeElement===input('root') || document.activeElement===document.body) picker.focus();
    } catch (error) {
      if (lookup===id) result.textContent = error==='Vault access is available only on macOS in this trial.'
        ? error : 'Can’t read this vault. Check the folder and permissions.';
    } finally {
      if (lookup===id) control('find').disabled = false;
    }
  }

  function connect(current: BriefDraft, command:string) {
    const prefs = ports.prefs();
    const path = command==='disconnect'?'':command==='unlink'?current.root:input('root').value;
    const hubs = path===current.root ? {...prefs.factory.hubs} : {};
    if (command==='link') {
      if (get('#brief-chooser').hidden || !input('hubs').value) return;
      hubs[current.group] = input('hubs').value;
    } else delete hubs[current.group];
    prefs.factory = {root:path,hubs};
    void ports.persist();
    update(current.value);
    if (current===session) configure(current);
    control(session?.hub?'read':'configure').focus();
  }

  async function summary(current: BriefDraft) {
    const box = get('#brief-summary'), read = control('read');
    read.disabled = true;
    box.textContent = 'Reading summary…';
    await current.loadVault();
    if (session!==current) return;
    read.disabled = false;
    read.textContent = 'Refresh';
    const data = current.vault;
    if (!data) {box.textContent = current.vaultError; return;}
    box.innerHTML = '<p class="brief-hint">Reported · '+esc(data.updated || 'Hub date unavailable')+'</p>'+
      sections(data).map(([name,text])=>'<h3>'+name+'</h3><p>'+summaryText(text)+'</p>').join('');
  }

  function compose(current: BriefDraft) {
    const body = get('#brief-body');
    if (!body.childElementCount) {
      body.innerHTML = choices(current);
      list(true);
      area('markdown').oninput = ()=>{
        get('#brief-feedback').textContent = '';
        control('copy').disabled = !area('markdown').value.trim();
      };
    }
    get('#brief-details').hidden = true;
    get('#brief-compose').hidden = false;
    root.scrollTop = 0;
    area(get('#brief-review').hidden?'next':'markdown').focus();
  }

  async function review(current: BriefDraft) {
    if (reviewing) return;
    const note = input('note')?.checked, vault = input('vault')?.checked;
    const status = get('#brief-error');
    reviewing = true;
    get('#brief-choices').inert = true;
    status.textContent = 'Preparing handover…';
    await Promise.all([note && current.loadNote(),vault && current.loadVault()]);
    if (current!==session) return;
    reviewing = false;
    get('#brief-choices').inert = false;
    const available = new Set(items.map(item=>item.row.key));
    const missing = [...selectedKeys].filter(key=>!available.has(key));
    for (const key of missing) selectedKeys.delete(key);
    if (missing.length) list(true);
    const error = (note && current.noteError) || (vault && current.vaultError) ||
      (missing.length && 'Removed unavailable conversations. Check your choices before continuing.');
    const visible = !get('#brief-compose').hidden;
    if (error) {
      status.textContent = error;
      if (visible) control('review').focus();
      return;
    }
    status.textContent = '';
    area('markdown').value = current.compose({next:area('next').value,verified:area('verified').value,
      note,vault,flag:input('flag')?.checked,related:[...selectedKeys]});
    generated = area('markdown').value;
    control('copy').disabled = false;
    get('#brief-feedback').textContent = '';
    get('#brief-choices').hidden = true;
    get('#brief-review').hidden = false;
    if (visible) {
      root.scrollTop = 0;
      area('markdown').focus();
    }
  }

  function change(discard=false) {
    const feedback = get('#brief-feedback');
    if (!discard && generated!==area('markdown').value) {
      feedback.innerHTML = 'Changing sources discards your Markdown edits. '+button('discard','Discard edits');
      control('discard').focus();
      return;
    }
    feedback.textContent = area('markdown').value = generated = '';
    get('#brief-review').hidden = true;
    get('#brief-choices').hidden = false;
    area('next').focus();
  }

  async function copyText(current: BriefDraft) {
    const field = area('markdown'), text = field.value;
    const feedback = get('#brief-feedback');
    try {
      await navigator.clipboard.writeText(text);
      if (session===current && field.value===text) feedback.textContent = 'Copied to clipboard.';
    } catch {
      if (session!==current || field.value!==text) return;
      feedback.textContent = 'Clipboard unavailable. Copy the selected text with ⌘C or Ctrl+C.';
      field.focus();
      field.select();
    }
  }

  root.addEventListener('click', event=>{
    const owner = event.target instanceof Element && event.target.closest<HTMLElement>('[data-brief]');
    if (!owner || !session || !session.matches(session.value,ports.prefs().factory)) return;
    const name = owner.dataset.brief;
    switch (name) {
      case 'close': ports.close(); break;
      case 'select': ports.select(owner.dataset.key!); break;
      case 'configure': configure(session); break;
      case 'find': void find(session); break;
      case 'link': case 'unlink': case 'disconnect': connect(session,name); break;
      case 'read': void summary(session); break;
      case 'compose': compose(session); break;
      case 'back':
        get('#brief-details').hidden = false;
        get('#brief-compose').hidden = true;
        control('compose').focus();
        break;
      case 'review': void review(session); break;
      case 'change': change(); break;
      case 'discard': change(true); break;
      case 'copy': void copyText(session); break;
    }
  });

  return {update,reset};
}
