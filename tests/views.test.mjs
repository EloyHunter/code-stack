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

test('profile restores local organization, filtered views and deliberately collapsed projects', () => {
  const raw={expanded:[], org:{aliases:{p:'Old name'},tags:{p:['local','local']},recent:['b','a']},
    views:[{name:'R&D',rule:{text:'release',mode:'archive',provider:'claude',days:30,byApp:true}}]};
  const prefs=ui.readPrefs(JSON.stringify(raw),false);
  assert.deepEqual(prefs.expanded,[]);
  assert.deepEqual(prefs.org.tags.p,['local']);
  assert.deepEqual(prefs.org.recent,['b','a']);
  assert.equal(prefs.org.aliases.p,'Old name');
  assert.deepEqual(prefs.views[0].rule,{...ui.defaultRule(),text:'release',mode:'archive',provider:'claude',days:30,byApp:true});
  assert.deepEqual(ui.readPrefs('{',false).expanded,['*']);
  assert.deepEqual(ui.readPrefs('{"views":[],"org":{"tags":{"x":2}}}',true).views,[]);
  assert.equal(ui.readPrefs('{}',false).org.aliases.p,undefined);
});

test('All projects remembers a per-profile layout and keeps it separate from filters', () => {
  const rule = {...ui.defaultRule(), provider:'codex', sort:'activity', tag:'shipping'};
  for (const value of [undefined, 'list', true, null, {}]) {
    assert.equal(ui.readPrefs(JSON.stringify({browseLayout:value}),false).browseLayout, 'projects');
  }
  const prefs = ui.readPrefs('{"browseLayout":"threads","expanded":["p1"]}',false);
  assert.equal(prefs.browseLayout,'threads');
  assert.deepEqual(prefs.expanded,['p1']);
  assert.equal(ui.dashboardMode(rule, prefs.browseLayout), 'search');
  assert.equal(ui.isFlat(rule, prefs.browseLayout), true);
  assert.equal(ui.dashboardMode(rule, 'projects'), 'browse');
  assert.equal(ui.isFlat(rule, 'projects'), false);
  assert.equal(ui.dashboardMode({...rule,text:'hello'}, 'projects'), 'search');
  for (const mode of ['pinned','hidden','recent','archive']) {
    const other = {...rule, mode};
    assert.equal(ui.dashboardMode(other, 'threads'), mode);
    assert.equal(ui.isFlat(other,'threads'), ui.isFlat(other,'projects'));
  }
});

test('the All projects switch exposes both choices and indicates the current layout', () => {
  for (const layout of ['projects','threads','map']) {
    const html = ui.layoutSwitch(layout);
    assert.match(html, /role="group"/);
    for (const tab of ['projects','threads','map']) {
      const button = html.match(new RegExp('<button[^>]*data-key="' + tab + '"[^>]*>'))?.[0];
      assert.ok(button);
      assert.ok(button.includes('aria-pressed="' + (tab === layout) + '"'));
    }
    assert.match(html, /Projects/);
    assert.match(html, /Threads/);
  }
});

test('query switches to a flat list and clearing returns to the tree', () => {
  const rule=ui.defaultRule();
  assert.equal(ui.isFlat(rule),false);
  assert.equal(ui.isFlat({...rule,text:' build '}),true);
  assert.equal(ui.isFlat({...rule,text:' '}),false);
  for(const mode of ['recent','archive'])assert.equal(ui.isFlat({...rule,mode}),true);
});

test('saved views restore search text longer than 256 characters', () => {
  const text = 'release '.repeat(39) + 'checklist';
  const saved = {views: [{name: 'Long query', rule: {...ui.defaultRule(), text}}]};
  const restored = ui.readPrefs(JSON.stringify(saved), false);
  assert.equal(restored.views[0].rule.text, text);
});

const row={key:'thread"1',title:'Duplicate <img>',project:'River',projectKey:'p',provider:'claude',branch:'fix/Button',path:'/fixture/River',
  updated:0,archived:false,pinned:false,reason:'',section:''};
test('thread list puts the title first and keeps app and branch in the accessible destination', () => {
  const html=ui.thread(row,'flat','',true);
  assert.match(html,/class="thread flat active"/);
  assert.match(html,/aria-label="Duplicate &lt;img&gt; · River · Claude · fix\/Button/);
  assert.match(html,/class="subject ell">Duplicate &lt;img&gt;<\/span>.*>River<\/span>/);
  assert.doesNotMatch(html,/class="(?:tile|arrow|branch)"|>Claude<|<img>/);
  assert.match(html,/data-action="thread-options" data-key="thread&quot;1"/);
  assert.match(html,/title="Claude"/);
  const other=ui.thread({...row, key:'second', project:'Harbor',provider:'codex'},'flat','',false);
  assert.match(other,/data-action="open" data-key="second"/);
  assert.match(other,/>Harbor<\/span>/);
  assert.match(other,/title="Codex"/);
  assert.match(ui.thread(row,'nested','',false),/class="bubble"/);
  assert.match(ui.thread(row,'quick','',false),/class="tile"/);
});

test('Threads reserves independent read and activity markers, also during a search', () => {
  for(const query of ['', 'Button']) {
    const html=ui.thread(row,'threads',query,false);
    assert.match(html,/class="thread-read".*class="subject ell".*class="thread-state".*class="source-glyph"/);
    assert.match(html,/data-action="open" data-key="thread&quot;1"/);
    assert.doesNotMatch(html,/<img>/);
  }
  assert.match(ui.layoutSwitch('threads'),/read-legend.*Unread.*Seen/);
  for(const style of ['nested','quick','flat'])assert.doesNotMatch(ui.thread(row,style,'',false),/thread-read|thread-state/);
});

test('list indicators distinguish confirmed, estimated and missing receipts from activity', () => {
  const status = (changes={}) => ui.threadIndicators({state:'working',finishedAt:null,unread:null,inferred:false,...changes},100);
  assert.equal(status().read,'');
  assert.equal(status().receipt,'Read status unavailable');
  assert.match(status().badge,/Working/);
  assert.equal(status({unread:false}).receipt,'Seen');
  assert.equal(status({unread:false,unreadInferred:true}).receipt,'Possibly seen');
  assert.equal(status({unread:true,unreadInferred:true}).receipt,'Possibly unread');
  assert.match(status({inferred:true}).status,/estimated/);
  assert.match(status({state:'waiting'}).badge,/Waiting/);
  assert.match(status({state:'stopped'}).badge,/Stopped/);
  assert.equal(status({state:'unknown',unread:true}).read,'unread');
  assert.equal(ui.threadIndicators(undefined,100).badge,'');
  assert.equal(status({state:'finished',finishedAt:101}).badge,'');
  assert.equal(status({state:'finished',finishedAt:10,inferred:true}).badge,'');
});

test('a visible row updates in place, expires the check and keeps unread until a receipt arrives', () => {
  const dot={dataset:{},classList:{toggle(){}}}, signal={dataset:{}};
  const button={title:'Thread · Project',querySelector:s=>s==='.thread-read'?dot:signal,
    setAttribute(key,value){this[key]=value;}};
  const item={state:'finished',finishedAt:10,unread:true,inferred:false};
  ui.updateThreadActivity(button,item,600009);
  assert.match(signal.innerHTML,/Finished/);
  assert.equal(button['aria-label'],'Thread · Project · Finished · Unread');
  ui.updateThreadActivity(button,item,600010);
  assert.equal(signal.innerHTML,'');
  assert.equal(dot.dataset.read,'unread');
  ui.updateThreadActivity(button,{...item,unread:false},600011);
  assert.equal(dot.dataset.read,'seen');
  assert.equal(button['aria-label'],'Thread · Project · Finished · Seen');
  ui.updateThreadActivity(button,undefined,600012);
  assert.equal(dot.dataset.read,'');
  assert.doesNotMatch(button['aria-label'],/Seen|Unread|Finished/);
});

test('results preserve destination, branch highlighting and literal user content', () => {
  const html=ui.thread(row,'flat','button',true);
  assert.match(html,/fix\/<mark>Button<\/mark>/);
  assert.match(html,/Duplicate &lt;img&gt;/);
  assert.doesNotMatch(html,/<img>/);
  assert.match(html,/data-key="thread&quot;1"/);
  assert.match(html,/River/);
  assert.match(html,/Claude/);
  assert.match(ui.thread(row,'quick','',false),/class="qrow"/);
});

test('tree preserves empty projects, explicit expansion and more history affordance', () => {
  const p={key:'p',name:'River',path:'',apps:['claude'],members:['p'],count:0,updated:0,pinned:true,threads:[]};
  assert.match(ui.project(p,true,'',false),/No threads in this view/);
  assert.match(ui.project({...p,count:4,threads:[row]},true,'',false),/Show all 4 threads/);
  assert.doesNotMatch(ui.project({...p,count:4,threads:[row]},false,'',false),/Duplicate/);
});

test('expanded empty project retains both source app badges', () => {
  const project = {key: 'both', name: 'Shared project', path: '', apps: ['codex', 'claude'],
    members: ['a', 'b'], count: 0, updated: 0, pinned: false, threads: []};
  const expanded = ui.project(project, true, '', false);
  for (const app of project.apps) {
    const collapsed = ui.project({...project, apps: [app]}, false, '', false);
    const badge = collapsed.match(/<span class="appName">(<svg\b[\s\S]*?<\/svg>)/)?.[1];
    assert.ok(badge, 'Collapsed project displays the ' + app + ' badge');
    assert.ok(expanded.includes(badge), 'Expanded project displays the ' + app + ' badge');
  }
});

test('ordinary browse offers one Last activity order and search still offers Relevance', () => {
  const rule = ui.defaultRule();
  for (const sort of ['relevance', 'activity']) {
    const options = ui.sortOptions({...rule, sort});
    assert.deepEqual(options.map(o => o.name), ['Last activity', 'Name']);
    assert.deepEqual(options.filter(o => o.selected).map(o => o.name), ['Last activity']);
  }
  assert.deepEqual(ui.sortOptions({...rule, text:'fix'}).map(o => o.name), ['Relevance', 'Last activity', 'Name']);
  assert.deepEqual(ui.sortOptions({...rule, mode:'recent'}).map(o => o.name), ['Last opened', 'Last activity', 'Name']);
});

test('agent panel preferences migrate and clamp while retaining organization and views', () => {
  const prefs = ui.readPrefs(JSON.stringify({agentWidth:9999, agentOpen:true, org:{hidden:['hidden-fixture']}, views:[]}), false);
  assert.equal(prefs.agentWidth, 560);
  assert.equal(prefs.agentOpen, true);
  assert.deepEqual(prefs.org.hidden, ['hidden-fixture']);
  assert.deepEqual(prefs.views, []);
  assert.equal(ui.readPrefs('{}',false).agentOpen,false);
  assert.equal(ui.readPrefs('{"agentWidth":"wide"}',false).agentWidth,376);
});

const readyAgent = id => ({id, state:'ready', hint:'Available', login:''});
const sampleThread = (id, agent='codex', archived=false) => ({
  id, agent, archived, title:'Synthetic discussion', updated:0,
  messages:[{role:'assistant',agent,text:'Fixture reply',at:0,context:false}]
});
const projectFixture = (name, key, count=1) => ({
  name, key, count, path:'/fixture/path', members:[key], apps:['codex','raw-app-id'],
  updated:0, threads:[{title:'Native title fixture',text:'Native transcript fixture'}]
});
function deferred() {
  let resolve, reject;
  const promise = new Promise((yes,no) => { resolve = yes; reject = no; });
  return {promise,resolve,reject};
}
function session(respond) {
  const calls = [];
  const org = ui.readPrefs('{"org":{"hidden":["hidden-key"]}}',false).org;
  const chat = new ui.ChatSession(async (key,args) => {
    calls.push({key,args});
    return respond(key,args);
  }, () => org, () => {});
  chat.reset('scope-one');
  return {chat,calls};
}

test('side chat keeps the original draft and workspace separate and forks only on Send', async () => {
  const row = {key:'a'.repeat(64),provider:'claude',title:'Local only',path:'/private'};
  const {chat,calls} = session(key => {
    if (key === 'chat_agents') return [readyAgent('codex'),readyAgent('opus')];
    if (key === 'chat_side') return {source:'binding',answer:'<b>Nearly done</b>'};
    throw Error('unexpected command');
  });
  await chat.refreshAgents();
  chat.thread = sampleThread('original');
  chat.draft = 'Private unsent draft';
  chat.context = 'Private overview';
  assert.equal(chat.startSide('scope-one',row),'');
  assert.equal(chat.draft,'');
  assert.equal(chat.context,'');
  assert.equal(chat.thread,null);
  chat.select('codex');
  await chat.list();
  await chat.attach();
  assert.equal(chat.agent,'opus');
  assert.match(ui.destination(chat),/Claude.*fresh copy/);
  assert.match(ui.conversation(chat),/How is this thread going/);
  await chat.suggest(0);
  assert.equal(calls.length,1);
  await chat.send();
  assert.equal(calls.at(-1).key,'chat_side');
  const first = calls.at(-1).args;
  assert.equal(first.key,row.key);
  assert.equal(first.agent,'opus');
  assert.deepEqual(first.recent,[]);
  assert.equal(first.source,null);
  assert.doesNotMatch(JSON.stringify(first),/Private|original|Local only|\/private/);
  assert.match(ui.conversation(chat),/&lt;b&gt;Nearly done/);
  chat.draft = 'Any blockers?';
  await chat.send();
  assert.equal(calls.at(-1).args.source,'binding');
  assert.deepEqual(calls.at(-1).args.recent,[{question:first.text,answer:'<b>Nearly done</b>'}]);
  chat.endSide();
  assert.equal(chat.agent,'codex');
  assert.equal(chat.thread.id,'original');
  assert.equal(chat.draft,'Private unsent draft');
  assert.equal(chat.context,'Private overview');
  assert.equal(chat.side,null);
  assert.deepEqual(calls.map(c=>c.key),['chat_agents','chat_side','chat_side']);
});

test('a side chat cannot retarget a send or leak a late answer after profile change', async () => {
  const row = {key:'b'.repeat(64),provider:'codex',title:'One'};
  const task = deferred();
  const {chat,calls} = session(key => {
    if (key==='chat_agents') return [readyAgent('codex')];
    if (key==='chat_side') return task.promise;
    if (key!=='chat_cancel') throw Error('unexpected command');
  });
  await chat.refreshAgents();
  assert.ok(chat.startSide('wrong',row));
  assert.ok(chat.startSide('scope-one',{...row,archived:true}));
  assert.ok(chat.startSide('scope-one',{...row,key:'last'}));
  assert.equal(chat.startSide('scope-one',row),'');
  chat.draft='Status?';
  const pending=chat.send();
  chat.endSide();
  assert.ok(chat.startSide('scope-one',{...row,key:'c'.repeat(64)}));
  assert.equal(chat.side.key,row.key);
  await chat.send();
  chat.reset('new');
  task.resolve({answer:'stale',source:'old'});
  await pending;
  assert.equal(chat.side,null);
  assert.doesNotMatch(ui.conversation(chat),/stale/);
  assert.deepEqual(calls.map(c=>c.key),['chat_agents','chat_side','chat_cancel']);
  assert.equal(calls[1].args.request,calls[2].args.request);
});

test('a failed fork leaves the draft intact and never sends an ordinary message', async () => {
  const {chat,calls}=session(key=>{
    if(key==='chat_agents')return [readyAgent('codex')];
    throw 'Fork unavailable';
  });
  await chat.refreshAgents();
  chat.startSide('scope-one',{key:'e'.repeat(64),provider:'codex',title:'Test'});
  chat.draft='Progress?';
  await chat.send();
  assert.equal(chat.draft,'Progress?');
  assert.equal(chat.error,'Fork unavailable');
  assert.deepEqual(calls.map(c=>c.key),['chat_agents','chat_side']);
});

test('workspace preview uses a fresh unfiltered metadata query and excludes native fields, hidden and inactive projects', async () => {
  let outgoing;
  const {chat,calls} = session((key,args) => {
    if (key === 'chat_agents') return [readyAgent('codex'),readyAgent('opus')];
    if (key === 'dashboard') {
      assert.deepEqual(args.query, {...ui.defaultRule(),sort:'activity',scope:'scope-one',org:args.query.org,expanded:[],all:[],limit:10000});
      return {scope:'scope-one',projects:[projectFixture('River','project-key'),projectFixture('Forest','other-key'),
        projectFixture('Hidden name','hidden-key'),projectFixture('Archived-only fixture','inactive-key',0),
        projectFixture('/fixture/exposed','safe-key'),projectFixture('uuid 0cb81251-fbc5-4de3-b5a2-0e888803fc33','uuid-key')]};
    }
    if (key === 'chat_send') { outgoing = args; return sampleThread('local-chat',args.agent); }
    assert.fail(key);
  });
  await chat.refreshAgents();
  chat.draft = 'Review the workspace';
  await chat.attach();
  const preview = chat.context;
  assert.match(preview,/4 active projects/);
  assert.match(preview,/River/);
  assert.match(preview,/Forest/);
  assert.doesNotMatch(preview,/fixture|native|Hidden name|raw-app-id|project-key|uuid/i);
  chat.select('opus');
  assert.deepEqual(calls.map(c=>c.key),['chat_agents','dashboard']);
  await chat.send();
  assert.equal(outgoing.context,preview);
  assert.equal(outgoing.agent,'opus');
  assert.equal(outgoing.id,null);
  assert.match(outgoing.request,/^[a-f\d]{32}$/);
  assert.equal(chat.context,'');
  assert.equal(chat.draft,'');
  chat.select('codex');
  chat.draft = 'Continue';
  await chat.send();
  assert.equal(outgoing.id,'local-chat');
  assert.equal(outgoing.context,'');
  assert.equal(outgoing.agent,'codex');
});

test('large workspace preview and composer enforce UTF-8 byte bounds', async () => {
  const projects = Array.from({length:800},(_,i)=>projectFixture('🌿'.repeat(80)+' '+i,'key-'+i));
  const preview = ui.workspaceOverview({projects},[]);
  assert.ok(Buffer.byteLength(preview) <= 24000);
  assert.match(preview,/800 active projects/);
  assert.match(preview,/Additional active projects/);
  const {chat} = session(() => [readyAgent('codex')]);
  await chat.refreshAgents();
  chat.draft = '🔥'.repeat(4000);
  assert.equal(chat.canSend,true);
  chat.draft += 'a';
  assert.equal(chat.canSend,false);
});

test('status retry and model selection preserve draft and never send automatically', async () => {
  const {chat,calls} = session(() => [{...readyAgent('codex'),state:'signed_out',login:'codex login'},{...readyAgent('opus'),state:'unknown'}]);
  chat.draft = 'A draft';
  await chat.refreshAgents();
  await chat.send();
  assert.equal(chat.canSend,false);
  chat.select('opus');
  assert.equal(chat.canSend,false);
  await chat.send();
  chat.select('codex');
  await chat.refreshAgents();
  assert.equal(chat.draft,'A draft');
  assert.equal(chat.status.login,'codex login');
  assert.deepEqual(calls.map(c=>c.key),['chat_agents','chat_agents']);
});

test('pending send blocks duplicates, switching and navigation; Stop retains draft', async () => {
  const run = deferred();
  const {chat,calls} = session(key => {
    if (key === 'chat_agents') return [readyAgent('codex'),readyAgent('opus')];
    if (key === 'chat_send') return run.promise;
    if (key === 'chat_cancel') return;
    assert.fail(key);
  });
  await chat.refreshAgents();
  chat.draft = 'Original draft';
  const reply = chat.send();
  await chat.send();
  chat.select('opus');
  await chat.list();
  assert.equal(chat.agent,'codex');
  assert.match(ui.conversation(chat),/Original draft/);
  await chat.stop();
  await chat.stop();
  assert.equal(calls.at(-1).args.request,chat.pending.request);
  run.reject('The reply was stopped.');
  await reply;
  assert.equal(chat.draft,'Original draft');
  assert.equal(chat.pending,null);
  assert.equal(chat.thread,null);
  assert.equal(chat.canSend,true);
  assert.deepEqual(calls.map(c=>c.key),['chat_agents','chat_send','chat_cancel']);
});

test('changing scope cancels the outstanding run and discards old replies and unfinished previews', async () => {
  const run = deferred(), overview = deferred();
  const {chat,calls} = session(key => {
    if (key === 'chat_agents') return [readyAgent('codex')];
    if (key === 'dashboard') return overview.promise;
    if (key === 'chat_send') return run.promise;
    if (key === 'chat_cancel') return;
    assert.fail(key);
  });
  await chat.refreshAgents();
  const attaching = chat.attach();
  chat.detach();
  chat.draft = 'Old scope draft';
  const replying = chat.send();
  chat.reset('scope-two');
  overview.resolve({scope:'scope-one',projects:[projectFixture('Old fixture','old-key')]});
  run.resolve(sampleThread('old-chat'));
  await Promise.all([attaching,replying]);
  assert.equal(chat.scope,'scope-two');
  assert.equal(chat.thread,null);
  assert.equal(chat.context,'');
  assert.equal(chat.draft,'');
  assert.deepEqual(calls.map(c=>c.key),['chat_agents','dashboard','chat_send','chat_cancel']);
});

test('history archives and restores the same Code Stack chat with no model call', async () => {
  const thread = sampleThread('local-id','opus');
  const {chat,calls} = session((key,args) => {
    if (key === 'chat_list') return [{...thread}];
    if (key === 'chat_archive') { thread.archived = args.archived; return; }
    if (key === 'chat_get') return {...thread};
    assert.fail(key);
  });
  chat.draft = 'Unsent new chat draft';
  await chat.list();
  assert.match(ui.historyView(chat),/Synthetic discussion/);
  await chat.archive('local-id',true);
  assert.doesNotMatch(ui.historyView(chat),/Synthetic discussion/);
  await chat.list(true);
  assert.match(ui.historyView(chat),/Restore Synthetic discussion/);
  await chat.open('local-id');
  assert.equal(chat.thread.archived,true);
  assert.equal(chat.agent,'opus');
  await chat.archive('local-id',false);
  assert.equal(chat.thread.archived,false);
  chat.newThread();
  assert.equal(chat.draft,'Unsent new chat draft');
  assert.ok(calls.every(c=>c.args.scope === 'scope-one'));
});

test('renders assistant and user messages as literal text, including context marker', () => {
  for (const role of ['assistant','user']) {
    const html=ui.message({role,agent:'opus',text:'<img src=x onerror=alert(1)>',at:0,context:true});
    assert.doesNotMatch(html,/<img/);
    assert.match(html,/&lt;img/);
    assert.equal(html.includes('Workspace overview attached'),role==='user');
  }
});

test('workspace preview removes native IDs embedded in aliases and inactive provider membership', () => {
  const projects = [
    'Team_local_0cb81251-fbc5-4de3-b5a2-0e888803fc33_Review',
    'Build_0123456789abcdef0123456789abcdef_Test',
    'Board session_123XYZabc789LMNqrs',
    'Usable title'
  ].map((label,i) => ({...projectFixture(label, 'synthetic-' + i), apps:['claude','codex']}));
  const text = ui.workspaceOverview({projects},[]);
  assert.match(text,/4 active projects/);
  assert.equal(text.match(/Unnamed project/g)?.length,3);
  assert.match(text,/Usable title/);
  assert.doesNotMatch(text,/0cb81251|01234567|123XYZ|codex|claude/i);
});

test('overview suggestion prepares a removable, inspectable draft with no provider call', async () => {
  const overview = deferred();
  const {chat,calls} = session(key => {
    if (key === 'dashboard') return overview.promise;
    assert.fail(key);
  });
  const preparing = chat.suggest(0);
  assert.equal(chat.draft,'Which projects were active recently?');
  assert.equal(chat.preparing,true);
  await chat.suggest(1);
  chat.draft = 'My edited draft';
  overview.resolve({scope:'scope-one',projects:[projectFixture('Atlas','synthetic-atlas')]});
  await preparing;
  assert.match(chat.context,/Atlas/);
  assert.match(ui.destination(chat),/Codex receives your message and the workspace overview/);
  chat.detach();
  await chat.suggest(0);
  assert.equal(chat.draft,'My edited draft');
  assert.equal(chat.context,'');
  chat.draft = '';
  await chat.suggest(1);
  assert.equal(chat.draft,'Help me plan my next coding session.');
  assert.equal(chat.context,'');
  assert.deepEqual(calls.map(c=>c.key),['dashboard']);
});

test('changing the receiving agent discloses recent conversation and attached overview together', async () => {
  const {chat,calls} = session(key => {
    if (key === 'chat_get') return sampleThread('new-discussion','opus');
    if (key === 'dashboard') return {scope:'scope-one',projects:[]};
    assert.fail(key);
  });
  await chat.open('new-discussion');
  assert.match(ui.destination(chat),/Opus receives your message and recent messages/);
  await chat.attach();
  chat.select('codex');
  assert.match(ui.destination(chat),/Codex receives your message, the workspace overview and recent messages from this chat/);
  assert.match(ui.destination(chat),/Previous replies may contain workspace details/);
  assert.deepEqual(calls.map(c=>c.key),['chat_get','dashboard']);
});

test('without a verified desktop profile chat rejects sends, status, context and history until rechecked', async () => {
  const {chat,calls} = session(() => [readyAgent('codex')]);
  await chat.refreshAgents();
  chat.reset('scope-one',false);
  chat.draft = 'Synthetic draft';
  await chat.refreshAgents();
  await chat.attach();
  await chat.send();
  await chat.list();
  await chat.open('synthetic-chat');
  await chat.archive('synthetic-chat',true);
  assert.equal(chat.canSend,false);
  assert.equal(chat.status,undefined);
  assert.equal(ui.destination(chat),'');
  assert.deepEqual(calls.map(c=>c.key),['chat_agents']);
  chat.reset('scope-one',true);
  chat.draft = 'Verified profile draft';
  assert.equal(chat.canSend,false);
  await chat.refreshAgents();
  assert.equal(chat.canSend,true);
});

const codexModels = ['gpt-6.2-astra', 'gpt-6.2-sol'];
const withModels = (id, models) => ({...readyAgent(id), models});
test('the sidebar includes a visible Model label associated with a native picker', async () => {
  const {readFile} = await import('node:fs/promises');
  const panel = await readFile(new URL('../src/chat-panel.ts', import.meta.url), 'utf8');
  assert.match(panel, /<label\b[^>]*for="chat-model"[^>]*>Model<\/label>/);
  assert.match(panel, /<select\b[^>]*id="chat-model"/);
});

test('switching providers recalls the model and only Send invokes the selected model', async () => {
  const {chat,calls} = session((key,args) => {
    if (key === 'chat_agents') return [withModels('codex',codexModels),withModels('opus',['opus'])];
    if (key === 'chat_send') return sampleThread('synthetic-thread',args.agent);
    assert.fail(key);
  });
  await chat.refreshAgents();
  chat.draft = 'First fixture';
  await chat.send();
  assert.equal(calls.at(-1).args.model,null);
  chat.draft = 'Second fixture';
  chat.selectModel(codexModels[1]);
  chat.select('opus');
  assert.deepEqual(calls.map(c => c.key), ['chat_agents','chat_send']);
  assert.equal(chat.draft,'Second fixture');
  await chat.send();
  assert.equal(calls.at(-1).args.model,'opus');
  chat.select('codex');
  chat.draft = 'Third fixture';
  await chat.send();
  assert.equal(calls.at(-1).args.model,codexModels[1]);
});

test('a removed model blocks sending until an explicit replacement is chosen', async () => {
  let models = codexModels;
  const {chat,calls} = session((key,args) => {
    if (key === 'chat_agents') return [withModels('codex',models)];
    if (key === 'chat_send') return sampleThread('synthetic-thread',args.agent);
    assert.fail(key);
  });
  await chat.refreshAgents();
  chat.selectModel(codexModels[0]);
  models = [codexModels[1]];
  await chat.refreshAgents();
  chat.draft = 'Keep this draft';
  assert.equal(chat.canSend,false);
  await chat.send();
  assert.deepEqual(calls.map(c => c.key), ['chat_agents','chat_agents']);
  assert.equal(chat.draft,'Keep this draft');
  chat.selectModel(null);
  await chat.send();
  assert.equal(calls.at(-1).key,'chat_send');
  assert.equal(calls.at(-1).args.model,null);
});

test('restores model choices from each profile and rejects changes during a pending send', async () => {
  const saved = ui.readPrefs(JSON.stringify({agentModels:{codex:codexModels[1]}}),false);
  const fresh = ui.readPrefs('{}',false);
  const run = deferred();
  const {chat,calls} = session(key => {
    if (key === 'chat_agents') return [withModels('codex',codexModels)];
    if (key === 'chat_send') return run.promise;
    assert.fail(key);
  });
  chat.reset('scope-one',true,saved.agentModels);
  await chat.refreshAgents();
  chat.draft = 'Saved profile';
  const pending = chat.send();
  assert.equal(calls.at(-1).args.model,codexModels[1]);
  chat.selectModel(codexModels[0]);
  run.resolve(sampleThread('synthetic-thread'));
  await pending;
  chat.draft = 'Same profile';
  await chat.send();
  assert.equal(calls.at(-1).args.model,codexModels[1]);
  chat.reset('scope-two',true,fresh.agentModels);
  await chat.refreshAgents();
  chat.draft = 'Fresh profile';
  await chat.send();
  assert.equal(calls.at(-1).args.model,null);
});

test('the model field offers a labeled refresh action independently of agent readiness', async () => {
  const {readFile} = await import('node:fs/promises');
  const panel = await readFile(new URL('../src/chat-panel.ts', import.meta.url), 'utf8');
  const field = panel.slice(panel.indexOf('<div id="chat-model-field"'), panel.indexOf('<div id="chat-title"'));
  assert.match(field, /iconButton\('refresh-models',\s*'[^']+',\s*'Refresh models'\)/);
  assert.match(panel, /case 'refresh-models':\s*void chat\.refreshAgents\(\)/);
});

test('refresh after a rejected model preserves the draft and requires a deliberate send', async () => {
  let models = codexModels;
  const {chat,calls} = session((key,args) => {
    if (key === 'chat_agents') return [withModels('codex',models)];
    if (key === 'chat_send' && !models.includes(args.model)) throw 'Model unavailable. Recheck models.';
    if (key === 'chat_send') return sampleThread('synthetic-thread',args.agent);
    assert.fail(key);
  });
  await chat.refreshAgents();
  chat.selectModel(codexModels[0]);
  chat.draft = 'Retry fixture';
  models = [codexModels[1]];
  await chat.send();
  assert.match(chat.error,/Recheck/);
  await chat.refreshAgents();
  assert.equal(chat.canSend,false);
  assert.equal(chat.draft,'Retry fixture');
  chat.selectModel(codexModels[1]);
  assert.deepEqual(calls.map(c => c.key), ['chat_agents','chat_send','chat_agents']);
  await chat.send();
  assert.equal(calls.at(-1).args.model,codexModels[1]);
  assert.equal(calls.at(-1).args.text,'Retry fixture');
});
