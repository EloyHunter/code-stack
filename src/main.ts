import './style.css';
import './chat.css';
import './project-note.css';
import './desk.css';
import { createBrief } from './brief';
import { deskKeys, deskModel, deskRows, deskTabs } from './desk';
import { createChatPanel } from './chat-panel';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { createWriter, escapeHtml as esc, moveFirst, toggle } from './helpers.mjs';
import { ic, logo } from './icons';
import { defaultRule, daysName, deskLabels, type DeskFilter, emptyPage, modeNames, providerName, readPrefs } from './model';
import type { MapRange, Mode, Page, Project, Provider, Row, Rule, ThreadFlags } from './model';
import { mapView, markMap } from './map';
import { activityKeys, finishWindow, mapTooltips, updateActivity, updateThreadActivity, watchStrip } from './map-activity';
import type { Activity, Watch } from './map-activity';
import { action, chips, count, dashboardMode, empty, hasFilter, isFlat, isMap, layoutSwitch, mac, project, rangeNames, rangeSwitch, sidebar, sortName, sortOptions, thread, toolbar } from './render';
import { closePanels, dismissMenu, element as el, filterPanel, flagPanel, inputField, linkPanel, menuKeys, openHelp, showForm, showMenu, sourcePanel, valueOf } from './panels';

const query=el<HTMLInputElement>('query'), jump=el<HTMLInputElement>('jump');
const feed=el('feed'), launcher=el('launcher'), rows=el('rows');
const write=createWriter((scope,prefs)=>invoke<void>('save_state',{scope,prefs}));
let prefs=readPrefs('{}'), rule=defaultRule(), page=emptyPage(), quickPage=emptyPage();
let scope='', initialized=false, quickOnly=false, busy=false, opening=false, first=true;
let displayedRule: Rule | null=null, displayedJump: string | null=null;
let active='', selected=-1, quickIndex=0, limit=80, error='', histories:string[]=[];
let browseSerial=0, quickSerial=0, loadSerial=0, browseTimer=0, quickTimer=0, toastTimer=0;
let returnSpot:{top:number;key:string;limit:number;histories:string[];mode:Mode}|null=null, launcherFocus:HTMLElement|null=null;
let lastFocusCheck=0, quickRevision=0;
let pendingMainIndex=-1, pendingQuickIndex=0;
const chatPanel=createChatPanel(()=>prefs,()=>void persist(),()=>loadState(false),(target,filled)=>{
  if(page.scope!==target.scope)return;
  const noted=new Set(page.noted);
  if(filled)noted.add(target.membership);else noted.delete(target.membership);
  page.noted=[...noted];
  if(showsDesk() && displayedRule===rule)drawDesk();
  for(const button of document.querySelectorAll<HTMLElement>('.project-note-button')){
    if(page.notes[button.dataset.key!]===target.membership)button.classList.toggle('saved',filled);
  }
});
const isQuick=()=>!launcher.hidden;
// Desk is the entry point. Keep the last ordinary browse layout in the profile.
let deskHome=true;
const showsDesk=()=>deskHome && rule.mode==='browse' && !rule.text.trim();
const showsMap=()=>!showsDesk() && isMap(rule,prefs.browseLayout);
const showsThreads=()=>rule.mode==='browse' && !showsDesk() && (deskHome || prefs.browseLayout==='threads');
const showsActivity=()=>showsDesk() || showsMap() || showsThreads();
const watchDock=el('watch-dock'), tooltips=mapTooltips(rows);
let watches:Watch[]=[], activity:Record<string,Activity>={};
let flags:ThreadFlags={};
let activityBusy=false, activityAgain=false, activityGeneration=0, expiryTimer=0;
let watchWrites=Promise.resolve(), watchBusy=false;
const pendingFinishes=new Set<string>();
const watchedSince=new Map<string,number>();
let finishToastTimer=0;
const foreground=()=>!document.hidden && document.hasFocus();
const mapOptions=()=>({watches,activity,flags});

// A list can grow to 10,000 rows. Sample only the viewport and a few nearby
// rows, including those reached by keyboard navigation or restored scroll.
const nearbyThreads=new Set<HTMLButtonElement>();
let viewportTimer=0;
const threadObserver=new IntersectionObserver(entries=>{
  const now=Date.now();
  let added=false;
  for(const entry of entries){
    const row=entry.target as HTMLButtonElement;
    if(!entry.isIntersecting || !row.isConnected){nearbyThreads.delete(row);continue;}
    nearbyThreads.add(row);
    updateThreadActivity(row,activity[row.dataset.key!],now);
    added=true;
  }
  if(added){
    window.clearTimeout(viewportTimer);
    viewportTimer=window.setTimeout(refreshActivity,100);
  }
},{root:feed,rootMargin:'180px 0px'});

function paintActivity() {
  window.clearTimeout(expiryTimer);
  const now=Date.now();
  if(showsDesk() && displayedRule===rule) {
    drawDesk();
  } else if(showsThreads()){
    for(const row of nearbyThreads)updateThreadActivity(row,activity[row.dataset.key!],now);
  } else if(showsMap()){
    updateActivity(rows,mapOptions());
    updateActivity(watchDock,mapOptions());
    tooltips.sync();
  }
  const expirations=Object.values(activity).filter(item=>item.state==='finished' && !item.inferred && item.finishedAt!==null)
    .map(item=>item.finishedAt!+finishWindow-now).filter(ms=>ms>0 && ms<=finishWindow);
  if(expirations.length && foreground() && showsActivity())expiryTimer=window.setTimeout(paintActivity,Math.min(...expirations)+1);
}
async function refreshActivity() {
  if(!initialized || !foreground() || !showsActivity() || quickOnly || isQuick() || displayedRule!==rule || page.scope!==scope)return;
  if(activityBusy){activityAgain=true;return;}
  const keys=showsDesk()?deskKeys(page,watches,active):showsMap()?activityKeys(page,watches):Array.from(nearbyThreads,row=>row.dataset.key!);
  const generation=activityGeneration, source=page;
  if(!keys.length)return;
  activityBusy=true;
  try {
    const values=await invoke<Record<string,Activity>>('map_activity',{scope,keys});
    if(generation===activityGeneration && page===source && displayedRule===rule && showsActivity()){activity=values;paintActivity();}
  } catch {
    if(generation===activityGeneration && page===source){
      activity={};paintActivity();await loadState(false);
      if(generation===activityGeneration)await reconnectWatches();
    }
  } finally {
    activityBusy=false;
    if(activityAgain){activityAgain=false;void refreshActivity();}
  }
}
function writeWatches(token:string, keys:string[]) {
  const next=watchWrites.then(()=>invoke<void>('watch_map',{scope:token,keys}));
  watchWrites=next.catch(()=>{});
  return next;
}
type Suspended = {origin:string; partial:string|null; items:Watch[]; expires:number};
let suspended:Suspended|null=null, recoveryTimer=0;
function forgetSuspended(restored=false) {
  if(suspended && !restored)void writeWatches(suspended.origin,[]).catch(()=>{});
  suspended=null;window.clearInterval(recoveryTimer);recoveryTimer=0;
}
function suspendWatches() {
  if(!suspended && scope && watches.length && !watchBusy){
    suspended={origin:scope,partial:null,items:[...watches],expires:Date.now()+30_000};
    recoveryTimer=window.setInterval(()=>{
      if(!suspended || Date.now()>=suspended.expires)forgetSuspended();
      else void loadState(false);
    },5000);
  }
}
function clearActivity(preserve=false) {
  if(!preserve)forgetSuspended();
  if(!preserve && scope && (watches.length || watchBusy))void writeWatches(scope,[]).catch(()=>{});
  activityGeneration++;activity={};watches=[];watchBusy=false;pendingFinishes.clear();
  watchedSince.clear();window.clearTimeout(finishToastTimer);
  window.clearTimeout(expiryTimer);tooltips.hide();
}
function drawWatches(map:boolean) {
  const visible=new Set(Array.from(rows.querySelectorAll<SVGElement>('.map-node'),node=>node.dataset.key));
  const destination=(key:string)=>visible.has(key)?key:page.map?.schedules.find(s=>visible.has(s.key) && s.runs.includes(key))?.key;
  watchDock.innerHTML=map?watchStrip(mapOptions(),destination):'';
  watchDock.hidden=!watchDock.firstElementChild;
}
async function reconnectWatches() {
  if(watchBusy || !initialized || !watches.length)return;
  const generation=activityGeneration;
  watchBusy=true;
  try {await writeWatches(scope,watches.map(w=>w.key));}
  catch(err){
    if(generation===activityGeneration){
      clearActivity();draw();notice('Watching stopped. '+errText(err));await loadState(false);
    }
  } finally{if(generation===activityGeneration)watchBusy=false;}
}
async function setWatch(key:string,add:boolean,owner:HTMLElement) {
  if(watchBusy || !initialized || !(showsMap() || showsDesk()) || page.scope!==scope || displayedRule!==rule)return;
  const row=page.results.find(r=>r.key===key);
  if(add && (!row || watches.some(w=>w.key===key)))return;
  if(add && watches.length>=24){notice('You can watch up to 24 conversations.');return;}
  forgetSuspended();
  const next=add?[...watches,{key,title:row!.title || 'Untitled thread'}]:watches.filter(w=>w.key!==key);
  const generation=activityGeneration, wasDock=watchDock.contains(owner);
  const started=Date.now();
  watchBusy=true;
  try {
    await writeWatches(scope,next.map(w=>w.key));
    if(generation!==activityGeneration)return;
    const restore=document.activeElement===owner;
    watches=next;
    if(add)watchedSince.set(key,started);
    else{pendingFinishes.delete(key);watchedSince.delete(key);}
    if(showsDesk() && displayedRule===rule)drawDesk();
    if(showsMap()){
      drawWatches(true); markMap(rows,page,active,mapOptions());
      if(restore){
        const nextButton=wasDock?watchDock.querySelector<HTMLButtonElement>('button'):
          Array.from(rows.querySelectorAll<HTMLButtonElement>('.map-watch-button')).find(b=>b.dataset.key===key);
        (nextButton ?? mapNode(active) ?? feed).focus({preventScroll:true});
      }
    }
    void refreshActivity();
  } catch(err){
    if(generation===activityGeneration){
      clearActivity();draw();notice(errText(err));await loadState(false);
    }
  }
  finally{if(generation===activityGeneration)watchBusy=false;}
}
function showFinishes() {
  if(!foreground())return;
  const titles=watches.filter(w=>pendingFinishes.has(w.key)).map(w=>w.title);
  pendingFinishes.clear();
  if(titles.length)notice(titles.join(' · ')+' finished.');
}
// The map has its own calendar range. The rolling activity filter waits for the lists.
const activeRule=()=>showsMap()?{...rule,days:0}:rule;
function mapWidth() {
  const style=getComputedStyle(rows);
  return rows.clientWidth-parseFloat(style.paddingLeft)-parseFloat(style.paddingRight);
}
function mapNode(key:string) {
  return Array.from(rows.querySelectorAll<SVGElement>('.map-node')).find(n=>n.dataset.key===key);
}
const errText=(err:unknown)=> typeof err==='string'?err:err instanceof Error?err.message:'The local workspace is unavailable.';
function notice(message:string) {
  window.clearTimeout(toastTimer);
  el('toast').textContent=message; el('toast').hidden=false;
  toastTimer=window.setTimeout(()=>el('toast').hidden=true,4000);
}
async function persist() {
  const current=scope;
  if (!initialized) return;
  try { await write(current,JSON.stringify(prefs)); }
  catch(err) { if(current===scope)notice('Couldn’t save preferences. '+errText(err)); }
}
function orgChanged() {
  chatPanel.notes.view(null,page);
  chatPanel.invalidateContext();
  void persist();
  void browse();
  if(isQuick())void quickSearch();
}
function expandedKeys() {
  return prefs.expanded.includes('*')?page.projects.slice(0,2).map(p=>p.key):prefs.expanded;
}
function appearance() {
  document.body.classList.toggle('night',prefs.night);
  document.body.classList.toggle('compact',prefs.compact);
  document.body.classList.toggle('folded',prefs.folded);
}
let sideHTML='';
function drawSidebar() {
  const side=el('side'), focused=document.activeElement;
  const html=sidebar(prefs,rule,page,selected,busy,deskHome);
  if(sideHTML===html)return;
  side.innerHTML=sideHTML=html;
  if(focused instanceof HTMLButtonElement && !focused.isConnected)restoreFocus({a:focused.dataset.action,k:focused.dataset.key});
}
function selectedNode(container:HTMLElement, key:string) {
  return Array.from(container.querySelectorAll<HTMLButtonElement>('button[data-action="open"]')).find(n=>n.dataset.key===key);
}
function restoreFocus(target:{a?:string;k?:string;origin?:string}|undefined) {
  if (!target?.a) return;
  const next=Array.from(el('workspace').querySelectorAll<HTMLElement|SVGElement>('button[data-action],.map-node')).find(n=>n.dataset.action===target.a && n.dataset.key===target.k && n.dataset.origin===target.origin && (n instanceof SVGElement || !!n.offsetWidth));
  next?.focus({preventScroll:true});
}

const inspector=el('brief'), chat=el('agent-panel'), caption=el('colTitle');
inspector.setAttribute('aria-label','Thread details');
const brief=createBrief(inspector,{invoke,prefs:()=>prefs,persist,notice,select:revealDesk,close:closeBrief});
const folded=new Set<string>(), expanded=new Set<string>();
let filter:DeskFilter='recent', deskLimit=80, briefVisible=true, overlay=false;
let deskHTML='', tabsHTML='';
let foldedDraft:{key:string;a?:string;k?:string}|undefined;
const deskRow=(key:string)=>Array.from(rows.querySelectorAll<HTMLButtonElement>('.desk-select')).find(n=>n.dataset.key===key);
// Details hides a mounted handover. It remains editable until the selection changes.
const hasDraft=()=>!!inspector.querySelector('#brief-next');

function syncOverlay() {
  const modal=!el('agent-shade').hidden;
  const covered=overlay && !inspector.hidden;
  inspector.inert=modal;
  document.querySelector('main')!.inert=el('side').inert=modal || covered;
  inspector.classList.toggle('overlay',covered);
  inspector.setAttribute('role',covered?'dialog':'complementary');
  if(covered)inspector.setAttribute('aria-modal','true');else inspector.removeAttribute('aria-modal');
}
function sizeDesk() {
  const dock=innerWidth>1150 ? chat.offsetWidth : 0;
  inspector.style.setProperty('--chat-space',dock+'px');
  const narrow=innerWidth-dock<1050;
  if(narrow!==overlay){
    overlay=narrow;
    briefVisible=!overlay || inspector.contains(document.activeElement) || hasDraft();
    if(showsDesk() && displayedRule===rule)syncBrief();
  }
  syncOverlay();
}
new ResizeObserver(sizeDesk).observe(chat);
new MutationObserver(sizeDesk).observe(el('agent-shade'),{attributes:true,attributeFilter:['hidden']});
new MutationObserver(()=>{
  // Closing docked chat can bring the inspector back before the next frame.
  sizeDesk();
  if(!chat.hidden)return;
  window.setTimeout(()=>{
    if(chat.hidden && overlay && !inspector.hidden && !inspector.inert && document.activeElement===document.body)
      inspector.querySelector<HTMLButtonElement>('[data-brief="close"]')?.focus({preventScroll:true});
  },0);
}).observe(chat,{attributes:true,attributeFilter:['hidden']});
window.addEventListener('resize',sizeDesk);
function syncBrief() {
  if(foldedDraft?.key!==active)foldedDraft=undefined;
  const row=briefVisible && showsDesk() && !cachePaused && initialized && displayedRule===rule && page.scope===scope
    ? page.results.find(r=>r.key===active) : undefined;
  inspector.hidden=!row;
  brief.update(row?{page,row,...mapOptions()}:null);
  syncOverlay();
}
function closeBrief() {
  briefVisible=false;
  syncBrief();
  if(foldedDraft?.key===active){
    restoreFocus(foldedDraft);
    foldedDraft=undefined; active='';
    if(rows.contains(document.activeElement))return;
  }
  (deskRow(active)??feed).focus({preventScroll:true});
}
function resetDesk() {
  brief.reset();
  foldedDraft=undefined;
  folded.clear(); expanded.clear(); filter='recent'; deskLimit=80;
  briefVisible=!overlay;
}
function drawDesk(reason:'refresh'|'tab'|'action'='action', disclosure?:HTMLElement) {
  const focused=document.activeElement;
  const options={...mapOptions(),expanded};
  let view=deskModel(page,options,filter,folded);
  let at=view.items.findIndex(i=>i.row.key===active);
  // Keep the handover open after folding its row. Remember the control
  // for focus return and leave the group folded across activity updates.
  if(at>=0 || reason==='tab' || filter!=='recent' || !hasDraft() || !page.results.some(r=>r.key===active)){
    foldedDraft=undefined;
  } else if(disclosure && foldedDraft?.key!==active){
    foldedDraft={key:active,a:disclosure.dataset.action,k:disclosure.dataset.key};
  }
  if(at<0 && !foldedDraft && active && reason!=='tab' && (hasDraft() || (reason==='refresh' && filter==='recent'))) {
    // A new result can push a row past the group preview. A wait can
    // also end while the owner is editing a handover. Preserve its target.
    const row=page.results.find(r=>r.key===active);
    if(row) {
      revealFamily(row);
      view=deskModel(page,options,filter,folded);
      at=view.items.findIndex(i=>i.row.key===active);
    }
  }
  if(at<0 && !foldedDraft){
    if(overlay)briefVisible=false;
    active=overlay?'':view.items[0]?.row.key??'';
  } else deskLimit=Math.max(deskLimit,at+1);
  if(selected>=0 && prefs.views[selected]?.deskFilter!==filter){
    selected=-1;
    drawSidebar();
    el('heading').querySelector('span')!.textContent='Desk';
  }
  const tabs=deskTabs(view,page);
  if(tabs!==tabsHTML) {
    const x=caption.firstElementChild?.scrollLeft??0;
    caption.innerHTML=tabsHTML=tabs;
    caption.firstElementChild!.scrollLeft=x;
  }
  const html=page.results.length?deskRows(view,page,mapOptions(),active,deskLimit):emptyMain();
  if(html!==deskHTML)rows.innerHTML=deskHTML=html;
  if(disclosure && foldedDraft && !Array.from(rows.querySelectorAll<HTMLElement>('.desk-fold,.desk-more'))
    .some(button=>button.dataset.action===foldedDraft?.a && button.dataset.key===foldedDraft?.k)){
    foldedDraft={key:active,a:disclosure.dataset.action,k:disclosure.dataset.key};
  }
  syncBrief();
  if(focused instanceof HTMLElement && !focused.isConnected && document.activeElement===document.body) {
    restoreFocus({a:focused.dataset.action,k:focused.dataset.key,origin:focused.dataset.origin});
    if(document.activeElement===document.body)(deskRow(active)??feed).focus({preventScroll:true});
  }
}
function selectDesk(key:string,show:boolean) {
  const button=deskRow(key);
  if(!button || displayedRule!==rule)return;
  active=key;
  if(show)briefVisible=true;
  markActive(true);
  if(show && overlay)inspector.querySelector('button')?.focus({preventScroll:true});
  else button.focus({preventScroll:true});
  if(!activity[key]) {
    window.clearTimeout(viewportTimer);
    viewportTimer=window.setTimeout(refreshActivity,120);
  }
}
function revealFamily(row:Row) {
  expanded.add(row.projectKey);
  for(const r of page.results)if(r.projectKey===row.projectKey)folded.delete(r.key);
  filter='recent';
}
function revealDesk(key:string) {
  const row=page.results.find(r=>r.key===key);
  if(!row || !showsDesk() || displayedRule!==rule)return;
  if(!deskRow(key)){
    revealFamily(row); active=key;
    drawDesk();
  }
  selectDesk(key,true);
}
function emptyMain() {
  if(initialized && !error && rule!==displayedRule)return empty('Searching local threads','Reading the matching projects and threads.');
  if(error)return empty('Workspace unavailable',error,'Try again','retry');
  if(first||busy)return empty('Reading local projects','Checking the local conversation index.');
  const filtered=hasFilter(activeRule());
  if(rule.text.trim()||filtered)return empty('No matching threads',rule.text.trim()?'No matches for “'+rule.text.trim()+'” in this view.':'Try another app or widen your filters.',filtered?'Clear filters':'Clear search',filtered?'reset':'clearquery');
  if(showsMap())return empty('No activity in this range','Choose another range, or refresh to look for new activity.','Source status','sources');
  if(rule.mode==='recent')return empty('No recently opened threads','Threads you open from Code Stack appear here.','All projects','home');
  if(rule.mode==='pinned')return empty('No pinned items','Pin a project or thread to keep it here.','All projects','home');
  if(rule.mode==='hidden')return empty('No hidden projects','Projects you hide in Code Stack appear here.','All projects','home');
  if(rule.mode==='archive')return empty('No archived threads','Archived conversations from your available apps appear here.','All projects','home');
  if(prefs.browseLayout==='threads')return empty('No active threads','Refresh to look for conversations or check which apps are available.','Source status','sources');
  return empty('No local projects',page.sources.some(s=>s.state==='unavailable')?'Check source status to see which apps are available.':'Refresh to look for local projects and conversations.','Source status','sources');
}
function draw() {
  const focused=document.activeElement;
  const owner=focused instanceof HTMLButtonElement||focused instanceof SVGElement?{a:focused.dataset.action,k:focused.dataset.key,origin:focused.dataset.origin}:undefined;
  appearance(); drawSidebar();
  const desk=showsDesk(), map=showsMap(), shown=activeRule();
  document.body.classList.toggle('on-desk',desk);
  const flat=!desk && isFlat(rule,prefs.browseLayout), projectKeys=new Set(expandedKeys());
  const showLayout=rule.mode==='browse' && !rule.text.trim();
  const heading=prefs.views[selected]?.name || (rule.mode!=='browse'?modeNames[rule.mode]:
    rule.text.trim()?'Search results':desk?'Desk':map?'Map · '+rangeNames[prefs.mapRange]:flat?'All threads':'All projects');
  const pending=initialized && rule!==displayedRule && !error;
  // Desk attention tabs are local. Notes use the ordinary filtered Threads query.
  const context=dashboardQuery(false);
  chatPanel.notes.view(initialized && !pending && !error && page.scope===scope && !cachePaused ?
    desk?{...context,mode:'search'}:context : null,page);
  const total=pending?0:flat||map||desk?page.total:page.projects.length;
  el('heading').innerHTML='<span class="ell">'+esc(heading)+'</span><small>'+total.toLocaleString()+'</small>';
  el('cmd').hidden=!!rule.text; el('clearquery').hidden=!rule.text;
  el('tools').innerHTML=toolbar(shown,!map);
  const tags=chips(shown,page); el('tokens').innerHTML=tags; el('tokens').hidden=!tags;
  el('list-caption').classList.toggle('thread-caption',flat||map||desk);
  el('list-caption').classList.toggle('map-caption',map);
  const ready=desk && initialized && !pending && !error && !cachePaused;
  if(!ready) {
    deskHTML=tabsHTML='';
    syncBrief();
    if(showLayout && !desk && (flat || map))caption.innerHTML=map?rangeSwitch(prefs.mapRange):layoutSwitch(prefs.browseLayout,true);
    else caption.textContent=pending?'Searching…':flat?count(page.total,'thread'):desk?'':'Project / thread';
  }
  const listStyle=showsThreads()?'threads':'flat';
  const body=pending||map||desk?'':flat?page.results.map(t=>thread(t,listStyle,rule.text,active===t.key,0,flags,page)).join(''):
    page.projects.map(p=>project(p,projectKeys.has(p.key),active,histories.includes(p.key),flags)).join('');
  const more=flat?page.results.length<page.total:page.projects.length>=limit;
  const listClass=flat?(rule.provider==='all'?'flat':'flat single-app'):'tree';
  threadObserver.disconnect();
  nearbyThreads.clear();
  window.clearTimeout(viewportTimer);
  if(ready)drawDesk('refresh');
  else if(map && !pending && page.results.length){
    rows.innerHTML=mapView(page,mapWidth(),mapOptions());
    markMap(rows,page,active,mapOptions());
  } else rows.innerHTML=body?'<div class="'+listClass+'">'+body+'</div><div id="map-tip" role="tooltip" hidden></div>'+
    (more && limit<10000?'<button class="ctl more-page"'+action('next')+'>Show more '+(flat?'threads':'projects')+'</button>':''):emptyMain();
  if(showsThreads()){
    for(const row of rows.querySelectorAll('.thread.flat'))threadObserver.observe(row);
  }
  drawWatches(map);
  if (owner && document.activeElement===document.body)restoreFocus(owner);
}
function drawQuick(loading=false) {
  const list=quickPage.results;
  el('qtag').textContent=loading?'Searching…':jump.value.trim()?count(quickPage.total,'matching thread'):'Recently opened and latest';
  el('qrows').innerHTML=list.length?list.map((t,i)=>thread(t,'quick',jump.value,i===quickIndex,i)).join(''):
    '<div class="qempty">'+esc(loading?'Searching local threads…':error|| (jump.value?'No matching threads':'No local threads available'))+
    (!loading && jump.value?' <button'+action('quick-clear')+'>Clear search</button>':'')+'</div>';
  if(list.length)jump.setAttribute('aria-activedescendant','quick-row-'+quickIndex);
  else jump.removeAttribute('aria-activedescendant');
}
function clearScope(preserve=false) {
  clearActivity(preserve);
  deskHome=true;resetDesk();
  browseSerial++; quickSerial++;
  displayedRule=null; displayedJump=null;pendingMainIndex=-1;pendingQuickIndex=0;
  closePanels(); prefs=readPrefs('{}'); flags={}; rule=defaultRule(); page=emptyPage(); quickPage=emptyPage();
  chatPanel.load('');
  scope=''; initialized=false; first=true; active=''; selected=-1; histories=[]; limit=80; returnSpot=null;
  query.value=''; jump.value=''; feed.scrollTop=0; el('toast').hidden=true;
  draw(); if(isQuick())drawQuick(true);
}
type LoadedState={scope:string;prefs:string;flags:ThreadFlags;quick:boolean;chatAvailable?:boolean;watchScopeInterrupted?:boolean};
let pendingStateRead:Promise<LoadedState>|null=null;
async function loadState(refreshOnChange=true) {
  const serial=++loadSerial;
  try {
    // Concurrent callers must receive the same one-time interruption signal.
    pendingStateRead??=invoke<LoadedState>('load_state').finally(()=>{pendingStateRead=null;});
    const value=await pendingStateRead;
    if(serial!==loadSerial)return;
    const chatAvailable=value.chatAvailable!==false;
    if(value.watchScopeInterrupted && scope!==value.scope)suspendWatches();
    if(suspended && Date.now()>=suspended.expires)forgetSuspended();
    if(suspended && suspended.partial===null && value.watchScopeInterrupted && value.scope!==suspended.origin)suspended.partial=value.scope;
    const recovery=suspended && value.scope===suspended.origin ? suspended : null;
    if(suspended && !recovery && value.scope!==suspended.partial)forgetSuspended();
    if(initialized && scope===value.scope){chatPanel.setAvailable(chatAvailable);return;}
    clearScope(!!suspended); scope=value.scope; prefs=readPrefs(value.prefs); initialized=true; quickOnly=value.quick;
    flags=value.flags ?? {};
    chatPanel.load(scope,quickOnly,chatAvailable);
    error=''; draw();
    if(recovery){
      const generation=activityGeneration;
      watchBusy=true;
      try {
        await writeWatches(scope,recovery.items.map(w=>w.key));
        if(generation!==activityGeneration)return;
        if(suspended===recovery && Date.now()<recovery.expires){
          watches=recovery.items;
          for(const w of watches)watchedSince.set(w.key,Date.now());
          forgetSuspended(true);
          draw();
        }
      } finally {
        if(generation===activityGeneration){
          watchBusy=false;
          if(suspended===recovery)forgetSuspended();
        }
      }
    }
    if(quickOnly && !isQuick())launch();
    else if(isQuick())void quickSearch();
    await browse();
    if(refreshOnChange && !busy && !cachePaused)void updateIndex('refresh');
  } catch(err) {
    if(serial!==loadSerial)return;
    clearScope(); error=errText(err); first=false; draw(); if(isQuick())drawQuick();
  }
}
function dashboardQuery(quick:boolean) {
  const r=quick?{...defaultRule(),mode:'quick',text:jump.value}:{...rule,mode:showsDesk()?'desk':dashboardMode(rule,prefs.browseLayout)};
  return {...r,scope,org:prefs.org,expanded:quick?[]:prefs.expanded,all:quick?[]:histories,limit:quick?40:limit,
    ...(!quick && showsDesk()?{limit:10000}:{}),
    ...(!quick && showsMap()?{days:0,range:prefs.mapRange,limit:300}:{})};
}
async function readDashboard(quick:boolean) {
  return invoke<Page>('dashboard',{query:dashboardQuery(quick)});
}
async function browse(resetTop=false) {
  window.clearTimeout(browseTimer);
  if(!initialized)return;
  const serial=++browseSerial;
  const token=scope;
  try {
    const next=await readDashboard(false);
    if(serial!==browseSerial || scope!==token)return;
    if(next.scope!==token){suspendWatches();clearScope(true);await loadState(false);return;}
    if(!rule.text && returnSpot)active=returnSpot.key;
    page=next; displayedRule=rule; first=false; error=''; draw(); void refreshActivity();
    if(resetTop)feed.scrollTop=0;
    if(!rule.text && returnSpot){feed.scrollTop=returnSpot.top;returnSpot=null;}
    if(pendingMainIndex>=0){
      const matches=rows.querySelectorAll<HTMLButtonElement>('.thread');
      active=matches[Math.min(matches.length-1,pendingMainIndex)]?.dataset.key||'';
      pendingMainIndex=-1;markActive(true);
    }
  } catch(err) {
    if(serial!==browseSerial || scope!==token)return;
    page=emptyPage(); displayedRule=null; error=errText(err); first=false; draw();
    forgetSuspended();
    await loadState(false);
  }
}
async function quickSearch() {
  window.clearTimeout(quickTimer);
  if(!isQuick() || !initialized)return;
  const serial=++quickSerial;
  const token=scope;
  try {
    const result=await readDashboard(true);
    if(serial!==quickSerial||!isQuick()||scope!==token)return;
    if(result.scope!==token){suspendWatches();clearScope(true);await loadState(false);if(isQuick())void quickSearch();return;}
    const previous=displayedJump===jump.value?quickPage.results[quickIndex]?.key:null;
    displayedJump=jump.value; quickPage=result;
    quickIndex=previous ? Math.max(0,result.results.findIndex(t=>t.key===previous)) :
      Math.max(0,Math.min(pendingQuickIndex,result.results.length-1));
    pendingQuickIndex=0;
    const top=previous?el('qrows').scrollTop:0;
    drawQuick();el('qrows').scrollTop=top;
  } catch(err){
    if(serial!==quickSerial||scope!==token)return;
    forgetSuspended();
    quickPage=emptyPage();drawQuick();notice(errText(err));await loadState(false);
  }
}
type IndexAction = 'refresh' | 'rebuild' | 'clear';
interface IndexRequest { action: IndexAction; changed?: string[] }
const indexQueue: IndexRequest[]=[];
let cachePaused=false;

async function updateIndex(action: IndexAction, changed?: string[]) {
  if(action==='clear'){cachePaused=true;clearActivity();resetDesk();draw();}
  const tail=indexQueue.at(-1);
  if(tail && action!=='clear' && tail.action!=='clear'){
    if(action==='rebuild')tail.action='rebuild';
    // A request without a provider list refreshes every available source.
    tail.changed=tail.changed && changed ? [...new Set([...tail.changed,...changed])] : undefined;
  } else if(action!=='clear' || tail?.action!=='clear'){
    indexQueue.push({action,changed});
  }
  if(busy)return;
  busy=true; drawSidebar();
  try {
    while(indexQueue.length){
      const next=indexQueue.shift()!;
      try {
        if(next.action==='clear'){
          await invoke<void>('clear_cache');
          clearActivity();
          chatPanel.invalidateContext();
          browseSerial++; quickSerial++; displayedRule=null; displayedJump=null;
          page=emptyPage(); quickPage=emptyPage(); active=''; returnSpot=null;
          draw(); if(isQuick())drawQuick();
          notice('Cached metadata cleared.');
        } else {
          await invoke<void>('refresh',{rebuild:next.action==='rebuild',changed:next.changed});
        }
      } catch(err){notice(errText(err));}
      await loadState(false);
      await browse();
      if(isQuick())await quickSearch();
    }
  } finally{busy=false;draw();}
}
function refresh(rebuild:boolean) {
  cachePaused=false;
  return updateIndex(rebuild?'rebuild':'refresh');
}

function rememberBrowse() {
  return {top:feed.scrollTop,key:active,limit,histories:[...histories],mode:rule.mode};
}
function changeRule(next:Rule, view=-1) {
  if(!rule.text && next.text) returnSpot=rememberBrowse();
  const sameBrowse=returnSpot?.mode===next.mode;
  if(!sameBrowse || (!rule.text && !next.text))returnSpot=null;
  rule=next;selected=view;active='';pendingMainIndex=-1;
  limit=!next.text && returnSpot?returnSpot.limit:80;
  histories=!next.text && returnSpot?[...returnSpot.histories]:[];
  query.value=rule.text;document.body.classList.remove('show');
  error='';draw();void browse(true);
}
function setQuery(text:string) {
  if(text===rule.text)return;
  if(!rule.text && text && !returnSpot){
    returnSpot=rememberBrowse();
  }
  rule={...rule,text}; pendingMainIndex=-1;selected=-1; query.value=text; active='';
  limit=!text && returnSpot?returnSpot.limit:80;
  histories=!text && returnSpot?[...returnSpot.histories]:[];
  browseSerial++; error=''; draw();
  window.clearTimeout(browseTimer);browseTimer=window.setTimeout(()=>void browse(true),85);
}
function launch() {
  dismissMenu();document.body.classList.remove('show');
  launcherFocus=document.activeElement instanceof HTMLElement?document.activeElement:null;
  launcher.hidden=false;launcher.classList.toggle('standalone',quickOnly);el('workspace').inert=true;
  quickRevision++;pendingQuickIndex=0;jump.value='';displayedJump=null;quickPage=emptyPage();quickIndex=0;drawQuick(true);jump.focus();void quickSearch();
}
async function closeQuick() {
  if(quickOnly){try{await invoke('close_launcher');}catch(err){notice(errText(err));}return;}
  quickSerial++;window.clearTimeout(quickTimer);
  launcher.hidden=true;el('workspace').inert=false;
  void refreshActivity();
  (launcherFocus?.isConnected?launcherFocus:query)?.focus({preventScroll:true});
}
function markQuick(index:number) {
  if(!quickPage.results.length)return;
  quickIndex=Math.max(0,Math.min(index,quickPage.results.length-1));
  const buttons=el('qrows').querySelectorAll<HTMLButtonElement>('.qrow');
  buttons.forEach((b,i)=>{
    b.classList.toggle('active',i===quickIndex);
    b.setAttribute('aria-selected',String(i===quickIndex));
  });
  jump.setAttribute('aria-activedescendant','quick-row-'+quickIndex);
  buttons[quickIndex]?.scrollIntoView({block:'nearest'});
}
function markActive(scroll:boolean) {
  if(showsMap()){markMap(rows,page,active,mapOptions());return;}
  if(showsDesk()){
    for(const button of rows.querySelectorAll<HTMLElement>('.desk-select')){
      const current=button.dataset.key===active;
      button.setAttribute('aria-pressed',String(current));
      button.classList.toggle('active',current);
      button.parentElement!.classList.toggle('chosen',current);
    }
    deskHTML='';
    syncBrief();
    if(scroll)deskRow(active)?.scrollIntoView({block:'nearest'});
    return;
  }
  const nodes=rows.querySelectorAll<HTMLButtonElement>('.thread');
  nodes.forEach(n=>n.classList.toggle('active',n.dataset.key===active));
  if(scroll)selectedNode(rows,active)?.scrollIntoView({block:'nearest'});
}
function getRow(key:string) {
  if(isQuick())return quickPage.results.find(t=>t.key===key);
  return page.results.find(t=>t.key===key)||page.projects.flatMap(p=>p.threads).find(t=>t.key===key);
}
async function open(key:string) {
  const row=getRow(key), token=scope;
  if(!row||opening||!initialized||(isQuick()?displayedJump!==jump.value:displayedRule!==rule))return;
  if(row.archived){openHelp(row,'Find this conversation in '+providerName(row.provider)+'’s archived list.');return;}
  // A scheduled run has no circle of its own, so its schedule stays selected.
  if(!isQuick() && (!showsMap() || mapNode(key))){active=key;markActive(false);}
  opening=true;
  try {
    const note=await invoke<string|null>('open_thread',{key});
    if(scope!==token)return;
    prefs.org.recent=moveFirst(prefs.org.recent,key,200);
    await persist();
    if(isQuick())await closeQuick();
    if(note)notice(note);
    if(!quickOnly)void browse();
  } catch(err){if(scope===token)openHelp(row,errText(err));}
  finally{opening=false;}
}
async function openSelection(quick:boolean) {
  const origin=scope, input=jump.value, revision=quickRevision, view=rule;
  if(quick && displayedJump!==input)await quickSearch();
  if(!quick && displayedRule!==view)await browse();
  if(origin!==scope || quick!==isQuick() || (quick && revision!==quickRevision))return;
  if(quick){
    if(jump.value===input && quickPage.results[quickIndex])await open(quickPage.results[quickIndex].key);
  } else if(rule===view){
    const firstRow=rule.text.trim()?rows.querySelector<HTMLButtonElement>('.thread'):null;
    const target=selectedNode(rows,active)||firstRow;
    if(target?.dataset.key)await open(target.dataset.key);
  }
}
function projectMembers(p:Project) { return p.members.length?p.members:[p.key]; }
function applySet(items:string[], keys:string[], add:boolean) {
  const values=new Set(items);
  keys.forEach(key=>add?values.add(key):values.delete(key));return [...values];
}
function togglePin(p:Project) {
  const keys=projectMembers(p), local=keys.some(k=>prefs.org.pins.includes(k));
  if(p.pinned&&!local){notice('Pinned in the source app.');return;}
  prefs.org.pins=applySet(prefs.org.pins,keys,!local);orgChanged();
}
function projectMenu(owner:HTMLElement,p:Project) {
  const keys=projectMembers(p),hidden=keys.some(k=>prefs.org.hidden.includes(k));
  const split=keys.some(k=>prefs.org.split.includes(k));
  showMenu(owner,[{name:p.name},{name:'Edit alias and tags…',key:'organize-project',value:p.key,icon:'bookmark'},
    {name:hidden?'Show project':'Hide project',key:'hide',value:p.key,icon:'folder'},
    {name:'Link projects…',key:'link',value:p.key,icon:'layers'},
    ...(keys.length>1||keys.some(k=>prefs.org.groups[k])?[{name:'Split projects',key:'split',value:p.key,icon:'branch'}]:[]),
    ...(split||keys.some(k=>prefs.org.groups[k]||Object.values(prefs.org.groups).includes(k))?[{name:'Restore automatic grouping',key:'automatic',value:p.key,icon:'layers'}]:[])]);
}
function editOrg(keys:string[], name:string, alias:boolean) {
  const tags=[...new Set(keys.flatMap(k=>prefs.org.tags[k]||[]))];
  const aliasValue=keys.map(k=>prefs.org.aliases[k]).find(Boolean)||'';
  showForm(alias?'Organize project':'Thread tags','<p>'+esc(name)+'</p>'+
    (alias?inputField('alias','Project alias',aliasValue,100):'')+inputField('tags','Tags (comma-separated)',tags.join(', '),500),'Save',d=>{
    const nextTags=[...new Set(valueOf(d,'tags').split(',').map(v=>v.trim()).filter(Boolean))].slice(0,32);
    for(const k of keys){
      if(nextTags.length)prefs.org.tags[k]=nextTags;else delete prefs.org.tags[k];
      if(alias){const label=valueOf(d,'alias');if(label)prefs.org.aliases[k]=label;else delete prefs.org.aliases[k];}
    }
    orgChanged();
  });
}
function saveView() {
  if(!initialized)return;
  if(prefs.views.length>=100){notice('Remove a saved view before adding another.');return;}
  const deskFilter=showsDesk()?filter:undefined;
  const view=deskFilter?'Desk · '+deskLabels[deskFilter]:modeNames[rule.mode];
  const summary=[rule.text && '“'+rule.text+'”',view,providerName(rule.provider),rule.days?daysName(rule.days):'',rule.section,rule.tag,
    page.choices.find(c=>c.key===rule.project)?.name,sortName(rule)].filter(Boolean).join(' · ');
  showForm('Save a view','<p>'+esc(summary)+'</p>'+inputField('name','View name','',64,true),'Save view',d=>{
    const name=valueOf(d,'name');if(!name)return;
    prefs.views.push({name,rule:{...rule},deskFilter});selected=prefs.views.length-1;void persist();draw();
  });
}
function resetFilters() {
  changeRule({...defaultRule(),text:rule.text,sort:rule.sort,mode:rule.mode});
}
function flagItem(key:string, run?:Row) {
  const verb=flags[key]===undefined?'Add flag':'Edit flag';
  const name=run ? [verb,new Date(run.updated).toLocaleString(),run.title].join(' · ') : verb+'…';
  return {name,key:'edit-flag',value:key,icon:'flag'};
}
function threadMenu(owner:HTMLElement, row:Row, point?:MouseEvent) {
  showMenu(owner,[{name:row.title || 'Untitled thread'},flagItem(row.key),
    {name:row.pinned?'Unpin thread':'Pin thread',key:'pin-thread',value:row.key,icon:'pin'},
    {name:'Edit tags…',key:'thread-tags',value:row.key,icon:'bookmark'},
    {name:'Thread details',key:'details',value:row.key,icon:'list'}],point);
}
function mapMenu(node:SVGElement, point?:MouseEvent, flaggedOnly=false) {
  const key=node.dataset.key!;
  const schedule=page.map?.schedules.find(s=>s.key===key);
  const keys=schedule ? schedule.runs.filter(k=>!flaggedOnly || flags[k]!==undefined) : [key];
  const items=keys.map(k=>flagItem(k,schedule ? getRow(k) : undefined));
  tooltips.hide();
  showMenu(node,[{name:node.dataset.mapTitle!},...items],point);
}
function editFlag(key:string) {
  const row=getRow(key);
  if(!row || !initialized || isQuick() || page.scope!==scope || displayedRule!==rule)return;
  const current=flags;
  tooltips.hide();
  flagPanel(row,flags[key],async comment=>{
    await invoke('set_thread_flag',{scope,key,comment});
    if(current!==flags)return;
    if(comment===null)delete flags[key];else flags[key]=comment;
    const top=rows.querySelector('.map-details')?.scrollTop;
    draw();
    if(top)rows.querySelector('.map-details')?.scrollTo(0,top);
  });
}
function handle(owner:HTMLElement) {
  const a=owner.dataset.action, key=owner.dataset.key||'', p=page.projects.find(v=>v.key===key);
  const member=p?projectMembers(p):[];
  if(rows.contains(owner) && displayedRule!==rule && key)return;
  switch(a){
    case 'sidebar':
      if(innerWidth<=820){document.body.classList.toggle('show');if(document.body.classList.contains('show'))el('side').querySelector('button')?.focus();}
      else{prefs.folded=!prefs.folded;appearance();void persist();if(prefs.folded)el('hamburger').focus();}
      break;
    case 'home':deskHome=false;prefs.browseLayout='projects';changeRule(defaultRule());break;
    case 'navigate':if(Object.hasOwn(modeNames,key)){deskHome=false;changeRule({...defaultRule(),mode:key as Mode});}break;
    case 'view':{
      const view=prefs.views[Number(key)];
      if(!view)break;
      deskHome=!!view.deskFilter;
      if(view.deskFilter){
        filter=view.deskFilter;
        deskLimit=80; briefVisible=!overlay; returnSpot=null;
      }
      changeRule({...view.rule},Number(key));
      break;
    }
    case 'delete-view':
      if(!prefs.views[Number(key)])return;
      showForm('Remove saved view?','<p>'+esc(prefs.views[Number(key)].name)+'</p>','Remove',()=>{
        prefs.views.splice(Number(key),1);if(selected===Number(key))selected=-1;else if(selected>Number(key))selected--;void persist();draw();
      });break;
    case 'provider':changeRule({...rule,provider:key as Provider});break;
    case 'layout':{
      if(!initialized || (key!=='desk' && key!=='projects' && key!=='threads' && key!=='map'))break;
      document.body.classList.remove('show');
      if(rule.mode==='browse' && !rule.text && selected<0 && key===(deskHome?'desk':prefs.browseLayout))break;
      deskHome=key==='desk';
      if(key!=='desk'){prefs.browseLayout=key;void persist();}
      if(deskHome){briefVisible=!overlay;filter='recent';}
      // Keep active filters when changing layout, leave library views and search.
      rule=rule.mode==='browse' && selected<0?{...rule,text:''}:defaultRule();
      selected=-1; query.value=''; active=''; pendingMainIndex=-1; returnSpot=null; error='';
      draw(); void browse(true);
      break;
    }
    case 'desk-recent':case 'desk-filter':
      if(!showsDesk() || displayedRule!==rule)break;
      if(key===filter)break;
      filter=(key||'recent') as DeskFilter;
      deskLimit=80; briefVisible=!overlay;
      drawDesk('tab');feed.scrollTop=0;
      caption.querySelector<HTMLButtonElement>('[aria-pressed=true]')?.focus({preventScroll:true});
      break;
    case 'desk-select':selectDesk(key,true);break;
    case 'desk-fold':
      if(folded.has(key)){
        folded.delete(key);
        const row=getRow(key);
        if(row)expanded.add(row.projectKey);
      } else folded.add(key);
      drawDesk('action',owner);
      break;
    case 'desk-more':
      if(expanded.has(key))expanded.delete(key);else expanded.add(key);
      drawDesk('action',owner);
      break;
    case 'desk-next':deskLimit+=80;drawDesk();break;
    case 'range':
      if(!initialized || !showsMap() || !Object.hasOwn(rangeNames,key) || key===prefs.mapRange)break;
      prefs.mapRange=key as MapRange;
      void persist();
      rule={...rule}; active=''; error='';
      draw(); void browse(true);
      break;
    case 'map-node':active=key;markActive(false);mapNode(key)?.focus();break;
    case 'project-note':{
      const membership=page.notes[key];
      if(!initialized || !membership || isQuick() || page.scope!==scope || displayedRule!==rule)break;
      tooltips.hide();
      if(inspector.contains(owner))owner.dataset.project=getRow(owner.dataset.origin??'')?.project||'Unfiled';
      void chatPanel.notes.open({scope,key,membership},owner);
      break;
    }
    case 'map-chat':{
      if(!initialized || !(showsMap() || showsDesk()) || isQuick() || page.scope!==scope || displayedRule!==rule)break;
      const row=page.results.find(r=>r.key===key);
      if(!row || row.archived)break;
      tooltips.hide();
      const origin=scope;
      void chatPanel.notes.close(false).then(closed=>{
        if(!closed || origin!==scope || !(showsMap() || showsDesk()) || displayedRule!==rule || getRow(key)!==row)return;
        const issue=chatPanel.startSide(scope,row);
        if(issue)notice(issue);
      });
      break;
    }
    case 'map-locate':{
      const node=mapNode(key);
      if(node){active=key;markActive(false);node.focus({preventScroll:true});node.scrollIntoView({block:'nearest'});}
      break;
    }
    case 'map-watch':case 'map-unwatch':void setWatch(key,a==='map-watch',owner);break;
    case 'sort':showMenu(owner,[{name:'Sort by'},...sortOptions(rule)]);break;
    case 'order':changeRule({...rule,sort:key as Rule['sort']});break;
    case 'filters':filterPanel(rule,page,prefs,r=>changeRule(r),showsMap());break;
    case 'remove':if(['project','provider','tag','days','byApp','section'].includes(key)){const field=key as keyof Rule;changeRule({...rule,[field]:defaultRule()[field]});}break;
    case 'reset':resetFilters();break;
    case 'clearquery':setQuery('');query.focus();break;
    case 'appearance':showMenu(owner,[{name:'Appearance'},{name:'Dark mode',key:'theme',icon:'moon',selected:prefs.night},{name:'Compact rows',key:'compact',icon:'list',selected:prefs.compact}]);break;
    case 'theme':prefs.night=!prefs.night;void persist();draw();break;
    case 'compact':prefs.compact=!prefs.compact;void persist();draw();break;
    case 'save':saveView();break;
    case 'cancel':closePanels();break;
    case 'launch':launch();break;
    case 'close':void closeQuick();break;
    case 'quick-clear':jump.value='';jump.focus();resetQuickResults();void quickSearch();break;
    case 'expand':prefs.expanded=toggle(expandedKeys(),key);void persist();void browse();break;
    case 'more':if(histories.includes(key))limit=Math.min(10000,Math.max(limit*2,(p?.threads.length||0)+80));else histories.push(key);void browse();break;
    case 'next':limit=Math.min(10000,limit+80);void browse();break;
    case 'open':void open(key);break;
    case 'project-options':if(p)projectMenu(owner,p);break;
    case 'pin-project':if(p)togglePin(p);break;
    case 'organize-project':if(p)editOrg(member,p.name,true);break;
    case 'hide':if(p){prefs.org.hidden=applySet(prefs.org.hidden,member,!member.some(k=>prefs.org.hidden.includes(k)));orgChanged();}break;
    case 'link':if(p)linkPanel(page,member,target=>{
      member.forEach(k=>{prefs.org.groups[k]=target;});prefs.org.split=applySet(prefs.org.split,[...member,target],false);orgChanged();
    });break;
    case 'split':case 'automatic':if(p){
      for(const [from,to] of Object.entries(prefs.org.groups)){if(member.includes(from)||member.includes(to))delete prefs.org.groups[from];}
      prefs.org.split=applySet(prefs.org.split,member,a==='split');orgChanged();
    }break;
    case 'thread-options':{const t=getRow(key);if(t)threadMenu(owner,t);break;}
    case 'edit-flag':editFlag(key);break;
    case 'run-flags':{const node=mapNode(key);if(node)mapMenu(node,undefined,true);break;}
    case 'pin-thread':if(getRow(key)?.pinned&&!prefs.org.pins.includes(key)){notice('Pinned in the source app.');break;}prefs.org.pins=toggle(prefs.org.pins,key);orgChanged();break;
    case 'thread-tags':{const t=getRow(key);if(t)editOrg([key],t.title,false);break;}
    case 'details':{const t=getRow(key);if(t)showForm('Thread details','<p>'+esc([providerName(t.provider),t.project,t.section,t.branch].filter(Boolean).join(' · '))+'</p><label>Title<input readonly value="'+esc(t.title)+'"></label><p>'+esc(t.path)+'</p>','',()=>{});break;}
    case 'sources':sourcePanel(page,busy);break;
    case 'clear-cache':showForm('Clear cached metadata?','<p>This removes indexed project and thread metadata for every profile on this computer. Code Stack keeps your saved views, pins and organization. Refresh to read the available sources again.</p>','Clear cache',()=>void updateIndex('clear'));break;
    case 'retry':void loadState(false).then(()=>cachePaused?browse():updateIndex('refresh'));break;
    case 'refresh':closePanels();void refresh(false);break;
    case 'rebuild':showForm('Rebuild the local index?','<p>Read project and thread metadata again from the available sources. Your saved views and organization are kept.</p>','Rebuild',()=>void refresh(true));break;
  }
}
document.addEventListener('click',e=>{
  const target=e.target instanceof Element?e.target:null;
  const owner=target?.closest<HTMLElement>('[data-action]');
  if(!owner){dismissMenu();if(target===launcher)void closeQuick();return;}
  if(el('menu').contains(owner))dismissMenu(true);else dismissMenu();
  handle(owner);
});
rows.addEventListener('dblclick',e=>{
  if(e.target instanceof Element && e.target.closest('.map-flag-mark'))return;
  const node=e.target instanceof Element?e.target.closest<SVGElement|HTMLElement>('.map-node,.desk-select'):null;
  if(node?.dataset.key)void open(node.dataset.key);
});
document.addEventListener('contextmenu',e=>{
  if(!(e.target instanceof Element) || !rows.contains(e.target) || displayedRule!==rule)return;
  const node=e.target.closest<SVGElement>('.map-node');
  if(node){e.preventDefault();mapMenu(node,e);return;}
  const owner=e.target.closest<HTMLElement>('.projectLink,.thread,.row-flag');
  if(!owner)return;e.preventDefault();
  const row=getRow(owner.dataset.key!);
  if(row){tooltips.hide();threadMenu(owner,row,e);return;}
  const button=owner.parentElement?.querySelector<HTMLElement>('[data-action$="-options"]');
  if(button)handle(button);
});
query.oninput=()=>setQuery(query.value);
function resetQuickResults() {
  quickRevision++;quickSerial++;pendingQuickIndex=0;displayedJump=null;quickIndex=0;quickPage=emptyPage();drawQuick(true);
}
jump.oninput=()=>{
  resetQuickResults();
  window.clearTimeout(quickTimer);quickTimer=window.setTimeout(()=>void quickSearch(),65);
};
function mapKeys(e:KeyboardEvent, node:SVGElement) {
  const nodes=Array.from(rows.querySelectorAll<SVGElement>('.map-node')), at=nodes.indexOf(node);
  let target=node;
  switch(e.key){
    case 'ContextMenu':case 'F10':
      if(e.key==='ContextMenu' || e.shiftKey){e.preventDefault();mapMenu(node);}
      return;
    case 'ArrowRight':case 'ArrowDown':target=nodes[Math.min(nodes.length-1,at+1)];break;
    case 'ArrowLeft':case 'ArrowUp':target=nodes[Math.max(0,at-1)];break;
    case 'Home':target=nodes[0];break;
    case 'End':target=nodes[nodes.length-1];break;
    case ' ':break;
    case 'Enter':
      // A schedule is not a conversation. Return selects it and shows its runs.
      if(!getRow(node.dataset.key||''))break;
      e.preventDefault();if(!e.repeat)void open(node.dataset.key||'');return;
    default:return;
  }
  e.preventDefault();
  active=target.dataset.key||'';markActive(false);target.focus();
}
document.addEventListener('keydown',e=>{
  if(e.isComposing || el<HTMLDialogElement>('dialog').open || menuKeys(e))return;
  const key=e.key;
  if(e.altKey&&e.code==='Space'){e.preventDefault();if(isQuick())void closeQuick();else launch();return;}
  if(isQuick()){
    const buttons=Array.from(launcher.querySelectorAll<HTMLButtonElement>('button')).filter(b=>b.offsetWidth&&b.tabIndex>=0);
    if(key==='Tab'){
      if(e.shiftKey&&document.activeElement===jump){e.preventDefault();buttons.at(-1)?.focus();}
      else if(!e.shiftKey&&document.activeElement===buttons.at(-1)){e.preventDefault();jump.focus();}return;
    }
    if(key==='Escape'){e.preventDefault();void closeQuick();return;}
    if(key==='ArrowUp'||key==='ArrowDown'){
      e.preventDefault();
      const step=key==='ArrowDown'?1:-1;
      if(displayedJump!==jump.value)pendingQuickIndex=Math.max(0,pendingQuickIndex+step);
      else markQuick(quickIndex+step);
      jump.focus();
    }
    if(key==='Enter'&&e.target===jump){e.preventDefault();void openSelection(true);}
    return;
  }
  if((e.metaKey||e.ctrlKey)&&key.toLowerCase()==='k'){
    e.preventDefault();
    void chatPanel.focusSearch().then(ok=>{if(ok){if(overlay && !inspector.hidden)closeBrief();query.focus();query.select();}});
    return;
  }
  if((e.metaKey||e.ctrlKey)&&key.toLowerCase()==='r'){e.preventDefault();void refresh(false);return;}
  if(key==='Tab' && overlay && !inspector.hidden && !inspector.inert && chat.hidden){
    const stops=Array.from(inspector.querySelectorAll<HTMLElement>('button:enabled,input:enabled,textarea:enabled,select:enabled,summary,[tabindex="0"]'))
      .filter(n=>n.offsetWidth && !n.closest('[inert]'));
    if(e.shiftKey && e.target===stops[0]){e.preventDefault();stops.at(-1)?.focus();}
    else if(!e.shiftKey && e.target===stops.at(-1)){e.preventDefault();stops[0]?.focus();}
    return;
  }
  if(key==='Escape'){
    if(chatPanel.escape(e.target)){e.preventDefault();return;}
    if(document.body.classList.contains('show')){document.body.classList.remove('show');el('hamburger').focus();}
    else if(!inspector.hidden){
      e.preventDefault();
      const back=inspector.querySelector<HTMLButtonElement>('[data-brief="back"]');
      if(back?.offsetWidth)back.click();else closeBrief();
    }
    else if(rule.text){setQuery('');query.focus();}else{
      const previous=active, inside=rows.contains(document.activeElement);
      active='';markActive(false);
      // Clearing the map selection removes its details, so keep focus on the circle.
      if(previous && inside)mapNode(previous)?.focus({preventScroll:true});
    }return;
  }
  const node=e.target instanceof Element?e.target.closest<SVGElement>('.map-node'):null;
  if(node){
    if(displayedRule===rule && !e.metaKey && !e.ctrlKey && !e.altKey)mapKeys(e,node);
    return;
  }
  const navTarget=e.target===query||e.target===feed||e.target===document.body||(e.target instanceof HTMLElement&&rows.contains(e.target));
  if(!navTarget)return;
  if(showsDesk() && displayedRule===rule && !e.metaKey && !e.ctrlKey && !e.altKey){
    const button=e.target instanceof Element?e.target.closest<HTMLButtonElement>('.desk-select'):null;
    const current=button?.dataset.key || active;
    if(key==='ArrowDown'||key==='ArrowUp'){
      const nodes=Array.from(rows.querySelectorAll<HTMLButtonElement>('.desk-select'));
      const index=nodes.findIndex(n=>n.dataset.key===current);
      const next=nodes[Math.max(0,Math.min(nodes.length-1,index+(key==='ArrowDown'?1:-1)))];
      if(next){e.preventDefault();selectDesk(next.dataset.key!,!overlay);}
    } else if(key==='Enter' && current && (e.target===feed || e.target===query || button)){
      e.preventDefault();selectDesk(current,true);
    } else if(button && (key==='ArrowLeft'||key==='ArrowRight')){
      const toggle=button.parentElement?.querySelector<HTMLButtonElement>('.desk-fold');
      if(toggle && toggle.getAttribute('aria-expanded')===String(key==='ArrowLeft')){
        e.preventDefault();toggle.click();
      } else if(key==='ArrowRight'){
        e.preventDefault();selectDesk(current,true);inspector.querySelector('button')?.focus();
      }
    }
    return;
  }
  if(key==='ArrowUp'||key==='ArrowDown'){
    if(displayedRule!==rule){
      e.preventDefault();
      pendingMainIndex=Math.max(0,pendingMainIndex+(key==='ArrowDown'?1:-1));
      return;
    }
    const buttons=Array.from(rows.querySelectorAll<HTMLButtonElement>('.thread'));
    if(!buttons.length)return;
    const focused=e.target instanceof HTMLElement && e.target.dataset.action==='open'?e.target.dataset.key:active;
    const i=buttons.findIndex(b=>b.dataset.key===focused);
    e.preventDefault();active=buttons[Math.max(0,Math.min(buttons.length-1,i+(key==='ArrowDown'?1:-1)))].dataset.key||'';
    if(e.target!==query)feed.focus({preventScroll:true});markActive(true);
  }
  if(key==='Enter'&&(e.target===query||e.target===feed)){
    e.preventDefault();void openSelection(false);
  }
});
function focusRefresh() {
  if(document.hidden || (Date.now()-lastFocusCheck<600 && !pendingFinishes.size))return;
  lastFocusCheck=Date.now();
  void loadState(false).then(async()=>{await reconnectWatches();showFinishes();void refreshActivity();chatPanel.focus();if(!cachePaused)void updateIndex('refresh');});
}
window.addEventListener('focus',focusRefresh);
document.addEventListener('visibilitychange',()=>{if(!document.hidden)focusRefresh();});
window.addEventListener('resize',()=>dismissMenu());
let feedWidth=0;
new ResizeObserver(([entry])=>{
  document.body.style.setProperty('--watch-dock-height',Math.ceil(entry.contentRect.height+1)+'px');
}).observe(watchDock);
new ResizeObserver(()=>{
  if(feed.offsetWidth===feedWidth)return;
  feedWidth=feed.offsetWidth;
  if(showsMap() && displayedRule===rule)draw();
}).observe(feed);
el('lens').innerHTML=ic('search');el('qlens').innerHTML=ic('search');
sizeDesk();
el('hamburger').innerHTML=ic('sidebar');el('clearquery').innerHTML=ic('x');
el('cmd').textContent=mac?'⌘ K':'Ctrl K';
el('qbottom').innerHTML='<button'+action('close')+'>'+logo+'Code Stack</button><span class="spacer"></span><span class="keyhint"><kbd>↑</kbd><kbd>↓</kbd> Navigate</span><span class="keyhint"><kbd>↵</kbd> Open thread</span>';
draw();
void loadState();
window.setInterval(()=>void refreshActivity(),10_000);
void listen<{scope:string;key:string;finishedAt:number}>('map-finished',({payload})=>{
  const since=watchedSince.get(payload.key);
  if(!initialized || payload.scope!==scope || since===undefined || !(payload.finishedAt>=since))return;
  pendingFinishes.add(payload.key);
  window.clearTimeout(finishToastTimer);
  finishToastTimer=window.setTimeout(showFinishes,80);
  void refreshActivity();
}).catch(()=>{});
void listen<string[]>('sources-changed',event=>{
  if(document.hidden || cachePaused || !Array.isArray(event.payload))return;
  const changed=event.payload.filter(provider=>provider==='codex' || provider==='claude');
  if(changed.length)void updateIndex('refresh',changed);
}).catch(()=>{});
