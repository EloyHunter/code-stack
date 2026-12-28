import { before, test } from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

let ui, model;
async function load(name) {
  const entry = fileURLToPath(new URL('../src/'+name+'.ts', import.meta.url));
  const output = await build({configFile:false, logLevel:'silent', build:{write:false,
    lib:{entry, formats:['es'], fileName:name}, minify:false}});
  const [bundle] = Array.isArray(output) ? output : [output];
  const code = bundle.output.find(file=>file.type==='chunk' && file.isEntry).code;
  return import('data:text/javascript;base64,' + Buffer.from(code).toString('base64'));
}
before(async () => {
  ui = await load('desk');
  model = await load('model');
});

const id = i => i.toString(16).padStart(64,'0');
const row = (i, projectKey='p', provider='codex') => ({
  key:id(i), title:'Duplicate <img>', project:'River & Lake', projectKey, provider,
  updated:i, path:'', branch:'', reason:'', section:'', archived:false, pinned:false
});
const edge = (a,b,kind='sidebar') => ({parent:id(a), child:id(b), kind});
const pageOf = (results, links=[]) => ({results, total:results.length, notes:{}, noted:[],
  map:{links, schedules:[], faded:[], omittedConnected:0}});
const signal = (state,inferred=false) => ({state,inferred,unread:null,finishedAt:null});
const listed = view => view.items.map(item => [item.row.key,item.depth]);

test('saved Desk filters survive a round trip only on a valid Desk view', () => {
  const rule = {...model.defaultRule(),provider:'codex',days:7};
  const view = {name:'Decisions',rule,deskFilter:'waiting'};
  const views = [view,{...view,deskFilter:'constructor'},{...view,rule:{...rule,mode:'archive'}},
    {...view,rule:{...rule,text:'inbox'}},{name:'Older view',rule}];
  const prefs = model.readPrefs(JSON.stringify({views}),false);
  assert.deepEqual(prefs.views[0],view);
  for (const other of prefs.views.slice(1)) assert.equal(other.deskFilter,undefined);
});

test('coverage excludes unavailable activity and counts actual receipts independently', () => {
  const page = pageOf([1,2,3,4].map(i=>row(i)));
  const activity = {[id(1)]:signal('unknown',true), [id(2)]:{...signal('unknown'),unread:false}};
  const tabs = () => ui.deskTabs(ui.deskModel(page,{activity},'recent'),page);
  assert.match(tabs(),/Activity available for 1 of 4 threads/);
  assert.doesNotMatch(tabs(),/Includes estimates/);
  activity[id(3)] = signal('working',true);
  assert.match(tabs(),/Activity available for 2 of 4 threads · Includes estimates/);
});

test('a collapsed family cannot hide an explicit wait, an unread result or a watch from its filter', () => {
  const page = pageOf([row(3),row(2),row(1)], [edge(1,2),edge(2,3)]);
  const options = {activity:{[id(1)]:signal('waiting',true), [id(2)]:signal('working',true),
    [id(3)]:{...signal('waiting'),unread:true}}, watches:[{key:id(3),title:'Duplicate'}]};
  const view = filter => ui.deskModel(page,options,filter,new Set([id(1)]));
  assert.deepEqual(listed(view('recent')),[[id(1),0]]);
  assert.equal(view('recent').items[0].children,2);
  for (const filter of ['waiting','unread','watches']) {
    assert.equal(view('recent').counts[filter],1);
    assert.deepEqual(listed(view(filter)),[[id(3),0]]);
  }
  assert.deepEqual(listed(view('working')),[[id(2),0]]);
  const expanded = ui.deskModel(page,options,'recent');
  assert.deepEqual(listed(expanded),[[id(1),0],[id(2),1],[id(3),2]]);
  const html = ui.deskRows(expanded,page,options,id(1),80);
  assert.match(html,/estimated|Likely busy/i);
  assert.match(html,/aria-expanded="true"/);
  assert.doesNotMatch(html,/<img>/);
  assert.match(html,/Duplicate &lt;img&gt;/);
  assert.match(html,/River &amp; Lake/);
});

test('equal labels do not join projects, and cycles, absent parents and forks cannot lose rows', () => {
  const rows = [row(5),row(4),row(3,'other'),row(2),row(1)];
  const page = pageOf(rows,[edge(1,2),edge(2,1),edge(1,3),edge(7,4),edge(1,5,'forked')]);
  const items = ui.deskModel(page,{},'recent').items;
  assert.deepEqual(items.map(i=>i.row.key).sort(),rows.map(r=>r.key).sort());
  for (const i of [3,4,5]) assert.equal(items.find(item=>item.row.key===id(i)).depth,0);
});

test('activity samples the newest per provider plus selection and watches even under another sort', () => {
  const rows = Array.from({length:300},(_,i)=>row(i+1,'p',i<150?'claude':'codex'));
  const page = pageOf(rows);
  const watches = [2,300].map(i=>({key:id(i),title:'Duplicate'}));
  const sampled = ui.deskKeys(page,watches,id(1));
  assert.equal(sampled.length,98);
  assert.equal(new Set(sampled).size,98);
  for (const i of [1,2,103,150,253,300]) assert.ok(sampled.includes(id(i)));
  const options = {flags:{[id(3)]:'',[id(400)]:'outside filter'},watches};
  const flagged = ui.deskModel(page,options,'flags');
  assert.deepEqual(listed(flagged),[[id(3),0]]);
  const recent = ui.deskModel(page,options,'recent');
  const html = ui.deskRows(recent,page,options,id(1),80);
  assert.equal((html.match(/data-action="desk-select"/g)??[]).length,80);
});
