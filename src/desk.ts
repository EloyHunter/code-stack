import {escapeHtml as esc, relativeAge} from './helpers.mjs';
import {ic, symbol, projectColors} from './icons';
import {deskLabels as labels, providerName} from './model';
import type {DeskFilter, Page, Row} from './model';
import {action, attr, count, empty} from './render';
import {threadIndicators} from './map-activity';
import type {ActivityView, Watch} from './map-activity';

const filters = Object.keys(labels) as DeskFilter[];
const preview = 5;
type Item = {
  row:Row; depth:number; children:number; collapsed:boolean; last:boolean;
  groupSize:number; more?:number;
};
type Options = ActivityView & {expanded?:Set<string>};

export function deskKeys(page:Page, watches:Watch[], selected:string) {
  const keys = new Set(watches.map(w=>w.key));
  if(selected && page.results.some(r=>r.key===selected))keys.add(selected);
  for(const app of ['codex','claude']) {
    const newest = page.results.filter(r=>r.provider===app).sort((a,b)=>b.updated-a.updated).slice(0,48);
    for(const row of newest)keys.add(row.key);
  }
  return [...keys];
}

// Resolve each family once, in query order. A new reply lifts its entire
// family. Forks and cross-project links remain available in the inspector.
function family(rows:Row[], parents:Map<string,Row>, folded:Set<string>) {
  const ordered:Row[] = [], children = new Map<string,Row[]>(), roots:Row[] = [];
  for(const row of rows) {
    let next:Row|undefined = row;
    const path:Row[] = [];
    while(next && !children.has(next.key)) {
      path.push(next);
      children.set(next.key,[]);
      next = parents.get(next.key);
    }
    if(next && path.includes(next))next=undefined; // Cut a cyclic edge.
    for(const item of path.reverse()) {
      (next ? children.get(next.key)! : roots).push(item);
      ordered.push(item);
      next=item;
    }
  }
  const sizes = new Map<string,number>();
  for(const row of ordered.reverse()) {
    const size=children.get(row.key)!.reduce((n,child)=>n+1+sizes.get(child.key)!,0);
    sizes.set(row.key,size);
  }
  const items:Item[]=[];
  const stack=roots.map(row=>({row,depth:0,last:true})).reverse();
  while(stack.length) {
    const node=stack.pop()!, key=node.row.key, group=children.get(key)!;
    const collapsed=folded.has(key);
    items.push({...node,children:sizes.get(key)!,collapsed,groupSize:rows.length});
    if(!collapsed)for(let i=group.length-1;i>=0;i--)stack.push({row:group[i],depth:node.depth+1,last:i===group.length-1});
  }
  return items;
}

export function deskModel(page:Page, options:Options, filter:DeskFilter, folded=new Set<string>()) {
  const {activity={},watches=[],flags={},expanded}=options;
  const watched=new Set(watches.map(w=>w.key));
  const groups=new Map<string,Row[]>(), index=new Map(page.results.map(r=>[r.key,r]));
  const counts={recent:0,waiting:0,working:0,unread:0,flags:0,watches:0};
  let available=0, estimates=0;
  for(const row of page.results) {
    const key=row.key, item=activity[key];
    const state=item && item.state!=='unknown', receipt=item?.unread!=null;
    if(state || receipt)available++;
    if((state && item.inferred) || (receipt && item.unreadInferred))estimates++;
    const matches={recent:true,waiting:item?.state==='waiting' && !item.inferred,working:item?.state==='working',
      unread:item?.unread===true,flags:Object.hasOwn(flags,key),watches:watched.has(key)};
    for(const name of filters)if(matches[name])counts[name]++;
    if(!matches[filter])continue;
    if(!groups.has(row.projectKey))groups.set(row.projectKey,[]);
    groups.get(row.projectKey)!.push(row);
  }
  const parents=new Map<string,Row>(), ambiguous=new Set<string>();
  if(filter==='recent')for(const {parent,child,kind} of page.map?.links ?? []) {
    const from=index.get(parent), to=index.get(child);
    if(!from || !to || from===to || from.projectKey!==to.projectKey || !['started','side','sidebar'].includes(kind))continue;
    if(parents.has(child) && parents.get(child)!==from)ambiguous.add(child);
    parents.set(child,from);
  }
  for(const key of ambiguous)parents.delete(key);
  const items:Item[]=[];
  for(const [key,rows] of groups) {
    const list=family(rows,parents,folded);
    if(filter==='recent' && expanded && list.length>preview) {
      const more=list.length-preview;
      if(!expanded.has(key))list.length=preview;
      list[list.length-1].more=expanded.has(key)?0:more;
    }
    items.push(...list);
  }
  return {items,filter,counts,available,estimates,watched};
}
type Desk = ReturnType<typeof deskModel>;

export function deskTabs(view:Desk,page:Page) {
  const {filter,counts,available,estimates}=view;
  const scope=page.total>counts.recent?'First '+counts.recent.toLocaleString()+' of '+page.total.toLocaleString()+' · ':'';
  const status=scope+'Activity available for '+available.toLocaleString()+' of '+count(counts.recent,'thread')+
    (estimates?' · Includes estimates':'');
  return '<span class="desk-tabs" role="group" aria-label="Show threads">'+filters.map(name=>
    '<button'+action('desk-filter',name)+' aria-pressed="'+(name===filter)+'">'+labels[name]+'<small>'+counts[name].toLocaleString()+'</small></button>'
  ).join('')+'</span><span class="desk-coverage" title="Checks the latest 48 threads per app, your selection and watches. Waiting requires an explicit signal.">'+status+'</span>';
}

export function deskRows(view:Desk,page:Page,options:Options,active:string,limit:number) {
  const {items,filter,watched}=view, now=options.now??Date.now();
  if(!items.length)return empty('No '+({recent:'threads',working:'working threads',waiting:'confirmed waits',unread:'unread signals',
    flags:'flags',watches:'watches'})[filter],filter==='flags' || filter==='watches'?'Choose a thread to flag or watch it.':'Only checked threads can show activity.',
    'Show recent','desk-recent');
  const visible=items.slice(0,limit);
  const colors=projectColors(visible.map(i=>i.row.projectKey));
  let html='', previous:string|undefined;
  for(const {row,depth,children,collapsed,last,groupSize,more} of visible) {
    const {key,projectKey,provider}=row;
    const project=row.project||'Unfiled', title=row.title||'Untitled thread';
    if(previous!==projectKey) {
      const membership=page.notes?.[projectKey], noted=membership && page.noted.includes(membership);
      html+='<h2 class="desk-group"><i style="color:'+colors.get(projectKey)+'">'+ic('folder')+'</i><span class="ell">'+esc(project)+'</span>'+
        '<small>'+groupSize.toLocaleString()+'</small>'+(noted?'<span title="Project note">'+ic('note')+'</span>':'')+'</h2>';
      previous=projectKey;
    }
    const item=options.activity?.[key], signal=threadIndicators(item,now), age=relativeAge(row.updated,now,true);
    const flagged=options.flags?.[key]!==undefined, watching=watched.has(key);
    const label=[title,project,providerName(provider),row.branch,age,signal.status,signal.receipt,
      flagged?'Flagged':'',watching?'Watching':'',depth?'Related thread':''].filter(Boolean).join(' · ');
    const badge=item?.inferred && signal.state==='waiting'?'Possible wait':
      item?.inferred && signal.state==='stopped'?'Likely stopped':signal.badge;
    const selected=active===key;
    html+='<div class="desk-line'+(depth?' child':'')+(last?' last-child':'')+(selected?' chosen':'')+'" style="--depth:'+Math.min(depth,5)+'">'+
      (children?'<button class="desk-fold"'+action('desk-fold',key)+' aria-expanded="'+!collapsed+'"'+
        attr((collapsed?'Show ':'Hide ')+count(children,'child thread')+' for '+title)+'>'+ic(collapsed?'right':'down')+'</button>':'')+
      '<button class="thread desk-select'+(selected?' active':'')+'"'+action('desk-select',key)+attr(label)+' aria-pressed="'+selected+'" aria-controls="brief">'+
      '<span class="desk-source" title="'+providerName(provider)+'">'+symbol(provider)+'</span>'+
      '<span class="ell desk-title">'+esc(title)+'</span>'+
      (children?'<small class="desk-count" title="'+count(children,'child thread')+'">'+ic('branch')+children+'</small>':'')+
      (flagged?ic('flag','desk-flag'):'')+(watching?ic('eye','desk-watch'):'')+
      '<span class="desk-spacer"></span>'+
      (signal.read==='unread'?'<i class="thread-read'+(item?.unreadInferred?' estimated':'')+'" title="'+signal.receipt+'" data-read="unread"></i>':'')+
      (badge?'<span class="thread-state" data-state="'+signal.state+'" title="'+signal.status+'">'+badge+'</span>':'')+
      '<span class="time">'+age+'</span></button></div>';
    if(more!==undefined)html+='<button class="desk-more"'+action('desk-more',projectKey)+' aria-expanded="'+!more+'">'+
      ic(more?'down':'right')+(more?'Show '+more.toLocaleString()+' more':'Show fewer')+'</button>';
  }
  return html+(items.length>limit?'<button class="ctl more-page"'+action('desk-next')+'>Show more threads</button>':'');
}
