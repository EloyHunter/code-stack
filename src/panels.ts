import { action, attr, count } from './render';
import { ic, symbol } from './icons';
import { escapeHtml as esc, relativeAge } from './helpers.mjs';
import { daysName, modeNames, providerName } from './model';
import type { Page, Prefs, Rule, Row } from './model';

export const element = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const dialog = element<HTMLDialogElement>('dialog');
const menu = element('menu');
const fields = element('fields');
export interface Item { name: string; key?: string; value?: string; selected?: boolean; icon?: string }
type Owner = HTMLElement | SVGElement;
type Confirm = (data: FormData) => void | false;
let confirm: Confirm|undefined;
let onReturn: Owner|null = null;
function focusBack() {
  const owner = onReturn;
  if (!owner) return;
  if (owner.isConnected) owner.focus({preventScroll:true});
  else {
    const nodes = Array.from(document.querySelectorAll<Owner>('button[data-action],.map-node'))
      .filter(el => el.dataset.key===owner.dataset.key && (el instanceof SVGElement || !!el.offsetWidth));
    const replacement = nodes.find(el => el.dataset.action===owner.dataset.action);
    (replacement || nodes.find(el=>el.matches('.thread,.map-node')) || element('query')).focus({preventScroll:true});
  }
}
export function dismissMenu(restore=false) {
  if (menu.hidden) return;
  menu.hidden=true;
  if (restore) focusBack();
}
export function showMenu(owner: Owner, items: Item[], point?: MouseEvent) {
  onReturn=owner;
  menu.innerHTML=items.map(item=>item.key ? '<button'+action(item.key,item.value||'')+'>'+
    (item.icon?ic(item.icon):'')+'<span>'+esc(item.name)+'</span>'+(item.selected?ic('check','check'):'')+'</button>':
    '<div class="sidelabel">'+esc(item.name)+'</div>').join('');
  menu.hidden=false;
  const rect=owner.getBoundingClientRect();
  const x=point ? point.clientX : rect.right-menu.offsetWidth;
  const y=point?.clientY ?? rect.bottom;
  const top=y+menu.offsetHeight+6>innerHeight ? (point?.clientY ?? rect.top)-menu.offsetHeight-5 : y+5;
  menu.style.left=Math.max(6, Math.min(x, innerWidth-menu.offsetWidth-6))+'px';
  menu.style.top=Math.max(6, Math.min(innerHeight-menu.offsetHeight-6,top))+'px';
  menu.querySelector('button')?.focus({preventScroll:true});
}
export function closePanels() {
  dismissMenu();
  if (dialog.open) dialog.close();
}
export function showForm(title: string, html: string, submit: string, callback: Confirm) {
  if (dialog.open) dialog.close();
  if (menu.hidden && !(document.activeElement instanceof HTMLButtonElement && menu.contains(document.activeElement))) {
    onReturn=document.activeElement instanceof HTMLElement || document.activeElement instanceof SVGElement ? document.activeElement : null;
  }
  dismissMenu();
  confirm=callback;
  element('dialog-title').textContent=title;
  fields.innerHTML=html;
  const button=element<HTMLButtonElement>('submit');
  button.disabled=false;
  button.textContent=submit;
  const cancel=dialog.querySelector<HTMLButtonElement>('[data-action="cancel"]')!;
  cancel.hidden=!submit;
  if (!submit) button.textContent='Done';
  dialog.showModal();
  const input=fields.querySelector<HTMLElement>('input,select,textarea');
  (input||button).focus();
}
element<HTMLFormElement>('form').onsubmit=e=>{
  e.preventDefault();
  const data=new FormData(element<HTMLFormElement>('form'));
  if (confirm?.(data)!==false) dialog.close();
};
dialog.onclose=()=>{
  if (dialog.open) return;
  fields.replaceChildren();
  confirm=undefined;
  focusBack();
};
export function flagPanel(row: Row, comment: string | undefined, save: (next: string | null) => Promise<void>) {
  const editing = comment !== undefined;
  const html = '<p class="flag-subject">' + ic('flag') + '<span>' + esc(row.title || 'Untitled thread') + '</span></p>' +
    '<label>Comment <span>(optional)</span><textarea name="comment" maxlength="1000" rows="4" placeholder="What do you want to remember?">' +
    esc(comment) + '</textarea></label>' +
    (editing ? '<button type="button" id="remove-flag">' + ic('trash') + 'Remove flag</button>' : '') +
    '<p role="alert" id="flag-error"></p>';
  showForm(editing ? 'Edit flag' : 'Add flag',html,editing ? 'Save changes' : 'Add flag',data=>{
    void commit(valueOf(data,'comment'));
    return false;
  });
  const input=fields.querySelector('textarea')!;
  const remove=fields.querySelector<HTMLButtonElement>('#remove-flag');
  const submit=element<HTMLButtonElement>('submit');
  if (remove) remove.onclick=()=>void commit(null);
  async function commit(next: string | null) {
    if (input.readOnly) return;
    input.readOnly=true;
    submit.disabled=true;
    if (remove) remove.disabled=true;
    try {
      await save(next);
      if (input.isConnected) dialog.close();
    } catch {
      if (!input.isConnected) return;
      element('flag-error').textContent='Couldn’t save the flag. Check your profile and try again.';
      input.readOnly=false;
      if (remove) remove.disabled=false;
      input.focus();
    } finally {
      if (input.isConnected) submit.disabled=false;
    }
  }
}
export function menuKeys(e: KeyboardEvent) {
  if (menu.hidden) return false;
  const buttons=Array.from(menu.querySelectorAll('button'));
  const i=buttons.indexOf(document.activeElement as HTMLButtonElement);
  switch(e.key) {
    case 'Escape': e.preventDefault(); dismissMenu(true); break;
    case 'ArrowUp': case 'ArrowDown':
      e.preventDefault(); buttons[(i+(e.key==='ArrowDown'?1:-1)+buttons.length)%buttons.length]?.focus(); break;
    case 'Home': e.preventDefault(); buttons[0]?.focus(); break;
    case 'End': e.preventDefault(); buttons[buttons.length-1]?.focus(); break;
    case 'Tab': dismissMenu(true); break;
  }
  return true;
}
export const inputField = (name: string, label: string, value: string, max: number, required=false) =>
  '<label>'+esc(label)+'<input name="'+esc(name)+'" maxlength="'+max+'" value="'+esc(value)+'"'+(required?' required pattern=".*\\S.*"':'')+'></label>';
function select(name: string, label: string, value: string, options: {key:string,name:string}[]) {
  return '<label>'+esc(label)+'<select name="'+esc(name)+'">'+options.map(option=>
    '<option value="'+esc(option.key)+'"'+(option.key===value?' selected':'')+'>'+esc(option.name)+'</option>').join('')+'</select></label>';
}
export const valueOf = (data: FormData, field: string) => String(data.get(field)||'').trim();
export function filterPanel(rule: Rule, page: Page, prefs: Prefs, done: (rule: Rule)=>void, ownRange = false) {
  const option=(key:string,name:string)=>({key,name});
  const tags=Array.from(new Set([rule.tag,...Object.values(prefs.org.tags).flat(),...prefs.views.map(v=>v.rule.tag)].filter(Boolean))).sort();
  const modes=Object.entries(modeNames).map(([key,label])=>option(key,label));
  const html=select('mode','Show',rule.mode,modes)+(ownRange?'':select('days','Last activity',String(rule.days),[0,1,7,30,90].map(n=>option(String(n),daysName(n)))))+
    select('project','Project',rule.project,[option('','All projects'),...page.choices])+
    select('section','Source section',rule.section,[option('','All sections'),...Array.from(new Set([...page.sections,rule.section].filter(Boolean))).map(v=>option(v,v))])+
    select('tag','Local tag',rule.tag,[option('','All tags'),...tags.map(v=>option(v,v))])+
    select('group','Group projects',rule.byApp?'app':'project',[option('project','Across apps'),option('app','By app')]);
  showForm('Filters',html,'Apply filters',d=>done({...rule,days:ownRange?rule.days:Number(valueOf(d,'days')),project:valueOf(d,'project'),section:valueOf(d,'section'),tag:valueOf(d,'tag'),
    byApp:valueOf(d,'group')==='app',mode:valueOf(d,'mode') as Rule['mode']}));
}
export function linkPanel(page: Page, exclude: string[], done: (target:string)=>void) {
  const choices=page.choices.filter(c=>!exclude.includes(c.key));
  if (!choices.length) { showForm('Link projects','<p>There are no other projects available to link.</p>','',()=>{});return; }
  showForm('Link projects','<p>Choose the project to display these threads under in Code Stack.</p>'+select('target','Link to','',[{key:'',name:'Choose a project…'},...choices]),'Link projects',d=>{const target=valueOf(d,'target');if(target)done(target)});
  fields.querySelector('select')!.required=true;
}
export function sourcePanel(page: Page, busy: boolean) {
  const sources=page.sources.map(s=>'<div class="source-info"><strong>'+symbol(s.provider)+providerName(s.provider)+' · '+esc(s.state)+'</strong><p>'+esc(s.message)+'</p><p>'+
    count(s.projects,'project')+' · '+count(s.threads,'thread')+(s.updated?' · '+relativeAge(s.updated):'')+'</p></div>').join('');
  const coverage='<p>Only local projects and threads in the selected profiles are indexed. Opening a thread on macOS was tested with Codex 26.1218.51550 and Claude 19.39161.7. Other versions open with a note. Opening on Windows is unverified and disabled.</p>';
  showForm('Source status',coverage+(sources || '<p>Source status will appear when the local index is available.</p>')+
    '<div class="source-controls"><button type="button" class="ctl"'+action('refresh')+(busy?' disabled':'')+'>Refresh</button> <button type="button" class="ctl"'+action('rebuild')+'>Rebuild index</button><button type="button" class="ctl"'+action('clear-cache')+'>Clear cache…</button></div>','',()=>{});
}
export function openHelp(row: Row, message: string) {
  const label=row.archived?'Archived thread':'Couldn’t open thread';
  showForm(label,'<p>'+esc(message)+'</p><label>Find in '+esc(providerName(row.provider))+'<input readonly value="'+esc(row.title)+'"'+attr('Title for native search')+'></label><button type="button" class="ctl" id="copy-title">Copy title</button><p role="status" id="copy-status"></p>','',()=>{});
  const field=fields.querySelector('input')!;
  const status=element('copy-status');
  element('copy-title').onclick=async()=>{
    try {
      await navigator.clipboard.writeText(field.value);
      status.textContent='Title copied.';
    } catch {
      field.focus(); field.select();
      status.textContent='Title selected. Use the Copy command to copy it.';
    }
  };
  fields.querySelector('input')?.select();
}
