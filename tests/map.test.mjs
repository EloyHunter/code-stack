import { before, test } from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

let ui;
before(async () => {
  const entry=fileURLToPath(new URL('./helpers/view-entry.ts',import.meta.url));
  const output=await build({configFile:false, logLevel:'silent', build:{write:false,
    lib:{entry,formats:['es'],fileName:'views'},minify:false}});
  const [bundle]=Array.isArray(output)?output:[output];
  const code=bundle.output.find(file=>file.type==='chunk'&&file.isEntry).code;
  ui=await import('data:text/javascript;base64,'+Buffer.from(code).toString('base64'));
});

const link = (parent, child, kind='started') => ({parent,child,kind});
const row = (key, projectKey='p1', extra={}) => ({key, title:'Title '+key, project:'Project '+projectKey, projectKey,
  provider:'claude', branch:'', path:'', updated:0, archived:false, pinned:false, reason:'', section:'', ...extra});
const page = (results, links=[], faded=[], extra={}) => ({projects:[], results, total:results.length-faded.length,
  choices:[], sections:[], sources:[], scope:'', map:{links,schedules:[],faded,omittedConnected:0,...extra}});

test('Map and Threads offer a keyboard-accessible project note separate from opening a thread', () => {
  const item = row('conversation', 'p1', {project:'Orbit & Co'});
  const thread = ui.thread(item,'threads','',false);
  assert.match(thread,/data-action="open" data-key="conversation"/);
  for (const html of [thread, ui.mapView(page([item]),900)]) {
    const buttons = [...html.matchAll(/<button\b[^>]*>/g)].map(m => m[0]);
    const notes = buttons.filter(b => b.includes('aria-label="Open project note for Orbit &amp; Co"'));
    assert.equal(notes.length,1);
    assert.match(notes[0],/data-action="project-note" data-key="p1"/);
    assert.doesNotMatch(notes[0],/disabled|tabindex="-1"/);
    assert.doesNotMatch(html,/<button\b(?:(?!<\/button>)[\s\S])*?<button\b/);
  }
});

test('note badges follow membership, distinguish duplicate rows and disable unresolved projects', () => {
  const items = [row('a'),row('b'),row('c','p2',{project:'Project p1'}),row('d','unknown',{project:'Unfiled'})];
  const view = {...page(items), notes:{p1:'group1',p2:'group2'}, noted:['group1']};
  const html = ui.mapView(view,800);
  assert.equal(html.match(/class="project-note-button saved"/g).length,1);
  assert.equal(html.match(/data-action="project-note"/g).length,3);
  assert.match(html,/data-key="unknown"[^>]+disabled/);
  const render = item => ui.thread(item,'threads','',false,0,{},view);
  for(const item of items.slice(0,2))assert.match(render(item),/project-note-button saved/);
  assert.match(render(items[1]),/data-origin="b"/);
  assert.doesNotMatch(render(items[2]),/project-note-button saved/);
  assert.match(render(items[3]),/data-key="unknown"[^>]+disabled/);
  const rerendered = items.map(t=>({dataset:{key:t.projectKey,origin:t.key}}));
  assert.equal(ui.findNoteButton(rerendered,'p1','b'),rerendered[1]);
  assert.equal(ui.findNoteButton(rerendered,'p1','gone'),undefined);
});

test('the map layout and its range are remembered with the profile and stay apart from search', () => {
  const prefs = ui.readPrefs('{"browseLayout":"map","mapRange":"yesterday"}',false);
  assert.equal(prefs.browseLayout,'map');
  assert.equal(prefs.mapRange,'yesterday');
  for (const mapRange of [undefined,'year',7,null]) {
    assert.equal(ui.readPrefs(JSON.stringify({mapRange}),false).mapRange,'week');
  }
  const rule = ui.defaultRule();
  assert.equal(ui.dashboardMode(rule,'map'),'map');
  assert.equal(ui.isFlat(rule,'map'),false);
  assert.equal(ui.dashboardMode({...rule,text:'fix'},'map'),'search');
  assert.equal(ui.isFlat({...rule,text:'fix'},'map'),true);
  for (const mode of ['recent','pinned','archive','hidden']) assert.equal(ui.isMap({...rule,mode},'map'),false);
  const html = ui.rangeSwitch('3days');
  assert.deepEqual([...html.matchAll(/data-key="([^"]+)"/g)].map(m=>m[1]),['today','yesterday','3days','week','month']);
  assert.match(html,/data-key="3days" aria-pressed="true"/);
  assert.equal(html.match(/aria-pressed="true"/g).length,1);
});

test('layout is independent of input order, stays in bounds and never overlaps circles', () => {
  const items = Array.from({length:160},(_,i)=>({key:'k'+i, group:'g'+(i%7 ? i%3 : i)}));
  const links = Array.from({length:60},(_,i)=>link('k'+(i%9),'k'+(i+20)));
  for (const width of [240,900]) {
    const layout = ui.mapLayout(items,links,width);
    assert.deepEqual(ui.mapLayout([...items].reverse(),[...links].reverse(),width),layout);
    assert.equal(layout.circles.length,items.length);
    layout.circles.forEach((a,i) => {
      assert.ok(a.x-a.r >= 0 && a.x+a.r <= layout.width && a.y-a.r >= 0 && a.y+a.r <= layout.height);
      for (const b of layout.circles.slice(i+1)) assert.ok(Math.hypot(a.x-b.x,a.y-b.y) >= a.r+b.r);
    });
  }
  assert.deepEqual(ui.mapLayout([],[],300).circles,[]);
});

test('circle size follows distinct visible lines, including lines to faded conversations', () => {
  const items = ['a','b','c','d'].map(key=>({key,group:key==='c'?'other':'same'}));
  const layout = ui.mapLayout(items,[link('a','b'),link('b','a','forked'),link('a','c'),link('a','missing'),link('d','d')],600);
  const radius = key => layout.circles.find(c=>c.key===key).r;
  assert.equal(radius('a'),ui.circleRadius(2));
  assert.equal(radius('b'),ui.circleRadius(1));
  assert.equal(radius('c'),ui.circleRadius(1));
  assert.equal(radius('d'),ui.circleRadius(0));
  assert.ok(radius('a') > radius('b') && radius('b') > radius('d'));
});

test('view fades connected conversations, labels projects and offers one keyboard stop', () => {
  const html = ui.mapView(page([row('a'),row('b','p2',{title:'<img> old',provider:'codex'})],[link('b','a','forked')],['b']),900);
  const nodes = [...html.matchAll(/<g class="(map-node[^"]*)"([^>]*)>/g)];
  assert.equal(nodes.length,2);
  assert.equal(nodes.filter(n=>/tabindex="0"/.test(n[2])).length,1);
  const old = nodes.find(n=>/data-key="b"/.test(n[2]));
  assert.match(old[1],/faded/);
  assert.match(old[2],/role="button"/);
  assert.match(old[2],/aria-label="&lt;img&gt; old, Project p2, Codex, outside the range, 1 connection, Forked from this: Title a"/);
  assert.doesNotMatch(nodes.find(n=>/data-key="a"/.test(n[2]))[1],/faded/);
  assert.doesNotMatch(html,/<img>/);
  assert.equal(html.match(/<line /g).length,1);
  assert.match(html,/Map of 1 conversation in 2 projects with 1 connection/);
  assert.match(html,/class="map-legend"[\s\S]*Project p1[\s\S]*Outside the range/);
  assert.doesNotMatch(html,/map-notice/);
  assert.match(html,/class="map beside"/);
  assert.match(ui.mapView(page([row('a')]),350),/class="map"/);
  const fills = [...html.matchAll(/class="map-dot"[^>]*fill="([^"]+)"/g)].map(m=>m[1]);
  assert.equal(new Set(fills).size,2);
});

test('a capped map says how much it leaves out', () => {
  const capped = {...page([row('a'),row('b')],[],[],{omittedConnected:3}),total:412};
  assert.match(ui.mapView(capped,600),/Showing 2 of 412 conversations.*3 more connected conversations not shown/);
});

test('details give both directions a reason and open through the ordinary action', () => {
  const data = page([row('a'),row('b'),row('c')],[link('a','b'),link('c','a','forked')]);
  assert.deepEqual(ui.connections(data,'a').map(c=>[c.row.key,c.reason]),[['b','Started from this'],['c','Forked from']]);
  assert.deepEqual(ui.connections(data,'b').map(c=>[c.row.key,c.reason]),[['a','Started from']]);
  const html = ui.mapDetails(data,'a');
  assert.match(html,/data-action="open" data-key="a"/);
  assert.match(html,/Project p1 · Claude/);
  assert.match(html,/data-action="map-node" data-key="c"/);
  assert.match(ui.mapDetails(data,'missing'),/Select a circle/);
});

const schedule = (parent, runs, extra={}) => ({key:'s', name:'Nightly check', parent, count:runs.length, runs, ...extra});

test('one flag follows a conversation into Threads, search and project rows, independent of title and activity', () => {
  const target=row('a'), duplicate=row('b','p1',{title:target.title});
  const flags={a:'Review "quotes" & <img>\nNext line'};
  const activity={a:{state:'working',unread:true}};
  const data=page([target,duplicate],[link('b','a','side')]);
  const html=ui.mapView(data,900,{flags,activity});
  assert.equal(html.match(/class="map-flag-mark"/g).length,1);
  assert.match(html,/class="map-flag-mark"[^>]+data-action="edit-flag" data-key="a"/);
  assert.match(html,/class="map-working"/);
  assert.match(html,/class="map-unread"/);
  assert.match(ui.mapDetails(data,'a',{flags}),/Edit flag for Title a/);
  assert.match(ui.mapDetails(data,'b',{flags}),/Add flag to Title a/);
  for (const style of ['threads','flat','nested']) {
    const item=ui.thread(target,style,'Title',false,0,flags);
    assert.match(item,/<\/button><button class="flag-button row-flag flagged" data-action="edit-flag" data-key="a"/);
    for(const content of [item,html]) {
      assert.match(content,/data-flag-comment="Review &quot;quotes&quot; &amp; &lt;img&gt;\nNext line"/);
      assert.doesNotMatch(content,/<img>/);
    }
    assert.doesNotMatch(ui.thread(duplicate,style,'',false,0,flags),/edit-flag/);
  }
  assert.doesNotMatch(ui.mapView(data,900,{flags:{}}),/map-flag-mark/);
});

test('a blank flag stays visible and grouped flags target individual scheduled runs', () => {
  const data=page([row('a'),row('new'),row('old')],[],[],{schedules:[schedule('a',['new','old'])]});
  const flags={old:''};
  const html=ui.mapView(data,640,{flags});
  assert.match(html,/data-flag-comment="" data-action="map-node" data-key="s"/);
  assert.match(html,/data-action="edit-flag" data-key="old"/);
  assert.match(ui.thread(row('old'),'threads','',false,0,flags),/row-flag flagged/);
  flags.new='Check again';
  const group=ui.mapView(data,640,{flags});
  assert.match(group,/data-flag-comment="2 flagged runs"/);
  assert.match(group,/data-action="run-flags" data-key="s"/);
  const details=ui.mapDetails(data,'s',{flags});
  assert.deepEqual([...details.matchAll(/data-action="edit-flag" data-key="([^"]+)"/g)].map(m=>m[1]),['new','old']);
  assert.doesNotMatch(ui.mapDetails(data,'a',{flags}),/Edit flag/);
});

test('small nodes expose the escaped full hover and focus title before opening', () => {
  const data = page([row('a'),row('b','none',{title:'Side <draft> review'}),row('r')], [link('a','b','side')],
    [],{schedules:[schedule('a',['r'],{name:'Nightly <check>'})]});
  const html = ui.mapView(data,640);
  for (const title of ['Side &lt;draft&gt; review','Nightly &lt;check&gt;']) {
    assert.ok(html.includes('data-map-title="'+title+'"'));
  }
  assert.match(html,/role="tooltip"/);
});

test('an unread dot survives expiry of the ten minute confirmed finish mark', () => {
  const key = 'a'.repeat(64);
  const finishedAt = Date.UTC(2026,11,26,12);
  const data = page([row(key)]);
  const render = (elapsed,state='finished',inferred=false) => ui.mapView(data,640,{
    now:finishedAt+elapsed, activity:{[key]:{state,finishedAt,unread:true,inferred}}
  });
  assert.match(render(599999),/class="map-finish"/);
  assert.match(render(599999),/class="map-unread"/);
  assert.doesNotMatch(render(600000),/class="map-finish"/);
  assert.match(render(600000),/class="map-unread"/);
  for (const state of ['unknown','stopped','waiting']) {
    assert.doesNotMatch(render(1,state),/class="map-finish"/);
  }
  assert.doesNotMatch(render(1,'finished',true),/class="map-finish"/);
  assert.doesNotMatch(render(-1),/class="map-finish"/);
});

test('schedule activity belongs to its latest listed run, even if the parent is working', () => {
  const data = page([row('parent'),row('latest'),row('older')],[],[],
    {schedules:[schedule('parent',['latest','older'])]});
  const active = {state:'working',finishedAt:null,unread:null,inferred:false};
  const options = {activity:{parent:active,older:active,latest:{
    state:'waiting',finishedAt:null,unread:true,unreadInferred:true,inferred:false
  }}};
  const html = ui.mapView(data,800,options);
  assert.equal(html.match(/class="map-working"/g).length,1);
  assert.match(html,/data-activity-key="latest"[^>]*data-map-status="Latest run · Waiting · Possibly unread"/);
  assert.match(ui.mapDetails(data,'s',options),/data-activity-label="latest">Waiting · Possibly unread/);
});

test('a recent modification alone gives neither a working nor finished nor unread mark', () => {
  const doc = page([row('thread','p1',{updated:Date.now()})]);
  const html = ui.mapView(doc,640);
  assert.match(html,/data-map-status="Status unavailable"/);
  assert.doesNotMatch(html,/class="map-(working|finish|unread)"/);
});

test('side chat targets a conversation or the selected run, never a schedule or its parent', () => {
  const data = page([row('a'),row('b','p1',{title:'<img> "child"'}),row('r1'),row('r2')],
    [link('a','b','side')],[],{schedules:[schedule('a',['r1','r2'])]});
  const targets = key => [...ui.mapDetails(data,key).matchAll(/data-action="map-chat" data-key="([^"]+)"/g)].map(m=>m[1]);
  assert.deepEqual(targets('a'),['a']);
  assert.deepEqual(targets('b'),['b']);
  assert.deepEqual(targets('s'),['r1','r2']);
  assert.deepEqual(targets('missing'),[]);
  assert.match(ui.mapDetails(data,'b'),/Start new chat/);
  assert.doesNotMatch(ui.mapDetails(data,'b'),/<img>/);
});

test('watch controls apply to individual conversations and allow removal from the Map', () => {
  const key = 'b'.repeat(64);
  const thread = row(key,'p1',{title:'Review the synthetic fixture'});
  const data = page([thread,row('r')],[],[],{schedules:[schedule(key,['r'])]});
  assert.match(ui.mapDetails(data,key),/data-action="map-watch"/);
  const scheduleDetails = ui.mapDetails(data,'s');
  assert.doesNotMatch(scheduleDetails,/data-action="map-watch" data-key="s"/);
  assert.match(scheduleDetails,/data-action="map-watch" data-key="r"/);
  const options = {watches:[{key,title:thread.title}], activity:{
    [key]:{state:'working',finishedAt:null,unread:null,inferred:false}
  }};
  const html = ui.watchStrip(options,()=>key);
  assert.match(html,/data-action="map-locate"/);
  assert.doesNotMatch(ui.mapView(data,640,options),/class="map-watches"/);
  assert.match(html,/Review the synthetic fixture/);
  assert.match(html,/Working/i);
  assert.match(html,/data-action="map-unwatch"/);
});

test('runs of a schedule become one small node that counts as one connection of its parent', () => {
  const data = page([row('a'),row('r1','none'),row('r2','none',{title:'<img> run'}),row('x')],
    [link('r1','x'),link('r2','x')],[],{schedules:[schedule('a',['r1','r2'],{count:5})]});
  const {nodes,links} = ui.mapModel({...data,total:7});
  assert.deepEqual([...nodes.keys()].sort(),['a','s','x']);
  assert.deepEqual(links,[link('a','s','scheduled'),link('s','x')]);
  assert.equal(nodes.get('s').row.projectKey,'p1');
  const html = ui.mapView({...data,total:7},900);
  assert.equal(html.match(/<line /g).length,2);
  assert.equal(html.match(/class="map-dot"/g).length,3);
  const small = html.match(/<g class="map-node small"([^>]*)>[\s\S]*?<\/g>/);
  assert.match(small[1],/role="button"/);
  assert.match(small[1],/data-action="map-node" data-key="s"/);
  assert.match(small[1],/aria-label="Nightly check, scheduled task with 5 runs, Project p1, Claude, 2 connections, Reports to: Title a/);
  assert.match(small[0],/class="map-hit"[^>]*r="12"/);
  assert.match(small[0],/class="map-count"[^>]*>5</);
  assert.equal(new Set([...html.matchAll(/class="map-dot"[^>]*fill="([^"]+)"/g)].map(m=>m[1])).size,1);
  assert.match(html,/Map of 7 conversations in 1 project with 2 connections/);
  assert.match(html,/Side chats and scheduled runs/);
  assert.doesNotMatch(html,/map-notice|Project none/);
  assert.equal(Number(html.match(/data-key="a"[\s\S]*?class="map-dot"[^>]* r="([^"]+)"/)[1]),ui.circleRadius(1));

  const details = ui.mapDetails(data,'s');
  assert.match(details,/<h2>Nightly check<\/h2>/);
  assert.match(details,/Reports to<\/span><span class="ell">Title a/);
  assert.match(details,/5 runs<\/h3><p>Showing the latest 2/);
  assert.deepEqual([...details.matchAll(/data-action="open" data-key="([^"]+)"/g)].map(m=>m[1]),['r1','r2']);
  assert.doesNotMatch(details,/<img>/);
  assert.match(ui.mapDetails(data,'a'),/Reports to this<\/span><span class="ell">Nightly check/);
});

test('a side chat is a small openable node in the project of its parent', () => {
  const data = page([row('a'),row('b','none'),row('c','none')],[link('a','b','side'),link('b','c','side')]);
  const {nodes} = ui.mapModel(data);
  assert.deepEqual(['a','b','c'].map(key=>nodes.get(key).row.projectKey),['p1','p1','p1']);
  assert.deepEqual(['a','b','c'].map(key=>nodes.get(key).parent),[undefined,'a','b']);
  const html = ui.mapView(data,600);
  assert.equal(html.match(/class="map-node small"/g).length,2);
  assert.match(html,/aria-label="Title b, side chat, Project p1, Claude, 2 connections/);
  const details = ui.mapDetails(data,'b');
  assert.match(details,/data-action="open" data-key="b"/);
  assert.match(details,/Side chat of<\/span><span class="ell">Title a/);
});

test('without a visible parent runs and side chats stay ordinary circles', () => {
  const data = page([row('r1','none'),row('b','none')],[link('hidden','b','side')],[],{schedules:[schedule('hidden',['r1'])]});
  const {nodes,links} = ui.mapModel(data);
  assert.deepEqual([...nodes.keys()],['r1','b']);
  assert.ok([...nodes.values()].every(node=>!node.parent && node.row.projectKey==='none'));
  assert.deepEqual(links,[]);
  assert.doesNotMatch(ui.mapView(data,600),/map-node small|Side chats/);
  // Records that point at each other still draw every conversation once.
  const loop = ui.mapView(page([row('a'),row('b')],[link('a','b','side'),link('b','a','side')]),600);
  assert.equal(loop.match(/class="map-dot"/g).length,2);
});

test('satellites stay small, close to their parent and clear of every other circle', () => {
  const items = Array.from({length:120},(_,i)=>({key:'k'+i, group:'g'+(i%2), ...(i>=40 && {parent:'k'+(i%8)})}));
  const links = [...items.filter(i=>i.parent).map(i=>link(i.parent,i.key,'side')),
    ...Array.from({length:20},(_,i)=>link('k'+(i%4),'k'+(i+10)))];
  const layout = ui.mapLayout(items,links,700);
  assert.deepEqual(ui.mapLayout([...items].reverse(),[...links].reverse(),700),layout);
  assert.equal(layout.circles.length,items.length);
  const at = new Map(layout.circles.map(c=>[c.key,c])), small = new Set(items.filter(i=>i.parent).map(i=>i.key));
  layout.circles.forEach((a,i) => {
    assert.ok(a.x-a.r >= 0 && a.x+a.r <= layout.width && a.y-a.r >= 0 && a.y+a.r <= layout.height);
    for (const b of layout.circles.slice(i+1)) {
      // Small circles have a pointer target of 24 px, which must not overlap another one.
      const room = small.has(a.key) && small.has(b.key) ? 24 : a.r+b.r;
      assert.ok(Math.hypot(a.x-b.x,a.y-b.y) >= room - 1e-6);
    }
  });
  for (const {key,parent} of items.filter(i=>i.parent)) {
    assert.ok(at.get(key).r < ui.circleRadius(0));
    // The most connected circle of each project is placed first, with free space around it.
    if (parent === 'k0' || parent === 'k1') assert.ok(Math.hypot(at.get(key).x-at.get(parent).x,at.get(key).y-at.get(parent).y) < 90);
  }
});

test('a single same-project sidebar chat has a visible count and title before selection', () => {
  const data=page(['creator','leaf'].map(key=>row(key,'p1',{provider:'codex'})),[link('creator','leaf','sidebar')]);
  assert.equal(ui.mapModel(data).nodes.get('leaf').parent,'creator');
  const html=ui.mapView(data,900);
  const creator=html.match(/<g class="map-node"[^>]*data-key="creator"[\s\S]*?<\/g>/);
  assert.match(creator[0],/map-sidebar-count[^>]*>1<\/text>/);
  assert.doesNotMatch(html+ui.mapDetails(data,'creator'),/Orchestrator/);
  const details=ui.mapDetails(data,'');
  assert.match(details,/data-action="map-node" data-key="leaf"/);
  assert.match(details.replace(/<[^>]*>/g,''),/Title leaf/);
  assert.match(ui.mapDetails(data,'leaf'),/data-action="open" data-key="leaf"/);
});

test('unselected Map lists each visible sidebar chat once by recency, including nested creators', () => {
  const duplicate={provider:'codex',title:'Review <draft>'};
  const rows=[row('root','p1',{provider:'codex'}),row('hub','p1',{provider:'codex',updated:20}),
    row('older','p1',{...duplicate,updated:10}),row('latest','p2',{...duplicate,project:'A & B',updated:30}),
    row('orphan','p1',{provider:'codex',updated:40})];
  const links=[link('root','hub','sidebar'),link('hub','older','sidebar'),link('hub','latest','sidebar'),
    link('hub','latest','sidebar'),link('hidden','orphan','sidebar'),link('hub','filtered','sidebar')];
  const details=ui.mapDetails(page(rows,links),'');
  const buttons=[...details.matchAll(/<button\b[^>]*data-action="map-node" data-key="([^"]+)"[^>]*>([\s\S]*?)<\/button>/g)];
  assert.deepEqual(buttons.map(m=>m[1]),['latest','hub','older']);
  const labels=buttons.map(m=>m[2].replace(/<[^>]*>/g,''));
  assert.match(labels[0],/Review &lt;draft&gt;/);
  assert.match(labels[0],/A &amp; B/);
  assert.match(labels[1],/Title hub/);
  assert.match(labels[2],/Review &lt;draft&gt;/);
  assert.match(labels[2],/Project p1/);
  assert.doesNotMatch(details,/<draft>|A & B|Title orphan/);
});

test('the sidebar overview puts in-range chats first and marks outside chats, newest first in each group', () => {
  const keys=['older','outside','recent','newest'];
  const rows=['root',...keys].map((key,i)=>row(key,'p1',{provider:'codex',updated:i*100}));
  const data=page(rows,keys.map(key=>link('root',key,'sidebar')),['outside','newest']);
  const details=ui.mapDetails(data,'');
  const buttons=[...details.matchAll(/<button\b[^>]*data-action="map-node" data-key="([^"]+)"[^>]*>([\s\S]*?)<\/button>/g)];
  assert.deepEqual(buttons.map(m=>m[1]),['recent','older','newest','outside']);
  for (const [,key,label] of buttons) {
    assert.equal(label.replace(/<[^>]*>/g,'').includes('Outside the range'),data.map.faded.includes(key));
  }
});

test('a Codex orchestrator can have both a creator and 16 sidebar chats', () => {
  const children=Array.from({length:16},(_,i)=>'child'+i);
  const data=page(['origin','hub',...children].map(key=>row(key,'p',{provider:'codex'})),
    [link('origin','hub','sidebar'),...children.map(child=>link('hub',child,'sidebar'))]);
  const {nodes,links}=ui.mapModel(data);
  const hub=nodes.get('hub');
  assert.equal(hub.sidebarParent,'origin');
  assert.equal(hub.parent,undefined);
  assert.deepEqual(hub.sidebarChildren,children);
  assert.ok(children.every(child=>nodes.get(child).parent==='hub'));
  const items=[...nodes.values()].map(({row,parent})=>({key:row.key,group:row.projectKey,parent}));
  const layout=ui.mapLayout(items,links,320);
  assert.deepEqual(ui.mapLayout([...items].reverse(),[...links].reverse(),320),layout);
  const at=new Map(layout.circles.map(c=>[c.key,c])), center=at.get('hub');
  assert.equal(center.r,ui.circleRadius(17));
  assert.equal(at.size,18);
  assert.ok(at.get('origin').y < center.y && center.r > at.get('origin').r);
  const distances=children.map(child=>Math.hypot(at.get(child).x-center.x,at.get(child).y-center.y));
  assert.ok(Math.max(...distances)-Math.min(...distances)<0.001);
  for(const a of layout.circles)for(const b of layout.circles)if(a!==b)
    assert.ok(Math.hypot(a.x-b.x,a.y-b.y)>=a.r+b.r+13.99);
  const html=ui.mapView(data,900,{flags:{hub:'Follow up'}});
  assert.match(html,/map-sidebar-count[^>]*>16<\/text>/);
  assert.match(html,/Orchestrator · 16 sidebar chats/);
  assert.match(html,/data-flag-comment="Follow up"/);
  assert.equal(html.match(/class="map-node small"/g).length,16);
  assert.equal(html.match(/<line /g).length,17);
  const details=ui.mapDetails(data,'hub');
  assert.match(details,/Created by<\/span><span class="ell">Title origin/);
  assert.match(details,/16 sidebar chats<\/h3>/);
  assert.equal(details.match(/data-action="map-node"/g).length,17);
  assert.match(ui.mapDetails(data,'child5'),/Created by<\/span><span class="ell">Title hub/);
  assert.match(ui.mapDetails(data,'child5'),/data-action="open" data-key="child5"/);
});

test('Codex sidebar links respect project boundaries, hidden endpoints and duplicate links', () => {
  const a=row('a','p1',{provider:'codex'}),b=row('b','p2',{provider:'codex'});
  const links=[link('a','b','sidebar'),link('a','b','sidebar'),link('a','missing','sidebar')];
  const result=ui.mapModel(page([a,b],links));
  assert.deepEqual(result.nodes.get('a').sidebarChildren,['b']);
  assert.equal(result.nodes.get('b').row.projectKey,'p2');
  assert.equal(result.nodes.get('b').parent,undefined);
  assert.equal(result.links.length,1);
  assert.doesNotMatch(ui.mapView(page([b],links),500),/data-sidebar-parent|map-sidebar-count/);
  assert.doesNotMatch(ui.mapView(page([a,b],[link('a','b')]),500),/data-sidebar-parent|map-sidebar-count/);
  const hint=ui.mapDetails(page([a,b]),'');
  assert.match(hint,/Select a circle/);
  assert.doesNotMatch(hint,/sidebar|map-node/i);
  assert.equal(ui.mapDetails(page([b],links),''),hint);
  assert.equal(ui.mapDetails(page([a,b],[link('a','b')]),''),hint);
});
