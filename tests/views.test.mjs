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

const noteTarget = {scope:'profile',key:'p',membership:'members'};
const readNote = (text='',revision=0) => ({note:{text,revision,id:revision?'saved':'',updated:revision},choices:[],version:''});

test('opening a project prepares local context and waits for review before one explicit Send', async () => {
  const calls=[];
  const invoke=async (command,args)=>{
    calls.push({command,args});
    if(command==='project_note')return readNote('Verify the export',2);
    if(command==='project_preview')return {token:'reviewed',context:'Verify the export',total:0,threads:[],blocked:false};
    if(command==='project_review')return 'approved';
    if(command==='project_send')return {answer:'Check the export.'};
    throw new Error('Unexpected command');
  };
  const editor=new ui.NoteEditor(noteTarget,invoke,()=>{});
  await editor.load();
  const discussion=new ui.ProjectDiscussion(editor,invoke,()=>{});
  await discussion.open({...ui.defaultRule(),mode:'map',range:'today'});
  discussion.draft='What should I check?';
  assert.equal(discussion.preview.context,'Verify the export');
  assert.deepEqual(calls.map(c=>c.command),['project_note','project_preview']);
  assert.equal(discussion.canSend,false);
  await discussion.review();
  await discussion.send();
  const sent=calls.filter(c=>c.command==='project_send');
  assert.equal(sent.length,1);
  assert.deepEqual(sent[0].args.target,noteTarget);
  assert.equal(sent[0].args.token,'reviewed');
  assert.equal(sent[0].args.request,'approved');
  assert.deepEqual(calls.find(c=>c.command==='project_review').args,{token:'reviewed',text:'What should I check?'});
});

async function projectSession(provider, target=noteTarget, initial='Local note') {
  const calls=[];
  let revision=initial?1:0, text=initial, match='one', blocked=false, fail=false, pause, write;
  let loseAck=false, failRead=false;
  const invoke=async (command,args)=>{
    calls.push({command,args:structuredClone(args)});
    if(command==='project_note'){
      if(args.edit){
        if(write){const wait=write;write=undefined;await wait;}
        if(args.edit.id!==(revision?'saved':'') || args.edit.revision!==revision)throw 'Stale revision';
        text=args.edit.text;
        revision++;
        if(loseAck){loseAck=false;throw new Error('lost save confirmation');}
      }else if(failRead){
        failRead=false;
        throw new Error('lost read');
      }
      return readNote(text,revision);
    }
    if(command==='project_preview'){
      const {data}=args;
      const scope=[target.key,match,data.query.range,data.agent].join('/');
      const reset=!!data.scope && data.scope!==scope;
      const prefix=JSON.stringify([text,reset?{}:data.evidence,reset?[]:data.history]);
      const result={token:prefix+scope,scope,reset,context:prefix,noteId:revision?'saved':'',revision,total:1,threads:[{handle:match}],blocked};
      if(fail){fail=false;throw new Error('transient');}
      if(pause){const wait=pause;pause=undefined;await wait;}
      return result;
    }
    if(command==='project_review')return String(calls.length);
    if(command==='project_send')return provider(args);
    if(command==='chat_cancel')return;
    throw Error('unexpected fake command');
  };
  const editor=new ui.NoteEditor(target,invoke,()=>{});
  await editor.load();
  const session=new ui.ProjectDiscussion(editor,invoke,()=>{});
  const query={...ui.defaultRule(),mode:'map',range:'today'};
  await session.open(query);
  return {editor,session,query,calls,replaceMatch(){match='two';},block(){blocked=true;},
    delayWrite(promise){write=promise;},external(value){text=value;revision++;},
    loseConfirmation(andRead=false){loseAck=true;failRead=andRead;},
    failNext(){fail=true;},pauseNext(promise){pause=promise;}};
}

test('a proposed project note waits for Apply and Undo writes back the original at the new revision',async()=>{
  const proposal='Verify the export with two accounts.';
  const {session,editor,calls}=await projectSession(()=>({answer:'Try a second account.',proposal}));
  const writes=()=>calls.filter(c=>c.command==='project_note' && c.args.edit).map(c=>c.args);
  session.draft='Suggest a note update.';
  await session.review();
  await session.send();
  assert.equal(session.proposal?.text,proposal);
  assert.equal(editor.draft,'Local note');
  assert.deepEqual(writes(),[]);
  await session.apply();
  assert.equal(editor.draft,proposal);
  await session.undo();
  assert.equal(editor.draft,'Local note');
  assert.deepEqual(writes(),[
    {target:noteTarget,edit:{kind:'save',id:'saved',revision:1,text:proposal}},
    {target:noteTarget,edit:{kind:'save',id:'saved',revision:2,text:'Local note'}},
  ]);
  assert.equal(calls.filter(c=>c.command==='project_send').length,1);
});

const proposedNote='<img onerror=bad>\nSecond line\n';
async function suggestion(initial='Local note',proposal=proposedNote) {
  const app=await projectSession(()=>({answer:'Suggestion ready.',proposal}),noteTarget,initial);
  app.session.draft='Suggest a note change.';
  await app.session.review();
  await app.session.send();
  return app;
}
const edits=calls=>calls.filter(c=>c.command==='project_note' && c.args.edit).map(c=>c.args.edit);

test('blank and multiline notes round-trip exactly, including a new note identity on first Apply',async()=>{
  for(const [original,next] of [['',proposedNote],[proposedNote,'']]){
    const {session,editor,calls}=await suggestion(original,next);
    assert.equal(session.proposal.base.text,original);
    assert.equal(session.proposal.text,next);
    await session.apply();
    assert.equal(editor.draft,next);
    assert.equal(JSON.parse(session.preview.context)[0],next);
    await session.undo();
    assert.equal(editor.draft,original);
    assert.equal(edits(calls)[0].id,original?'saved':'');
    assert.equal(edits(calls)[1].id,'saved');
    assert.equal(session.noteChange,undefined);
    assert.equal(calls.filter(c=>c.command==='project_send').length,1);
  }
});

test('discarded, malformed and out-of-scope suggestions never become edits or request history',async()=>{
  for(const action of ['discard','malformed','scope','provider','filter']){
    const app=action==='malformed' ? await projectSession(()=>({answer:'NOTE_UPDATE broken',localOnly:true})) : await suggestion();
    const {session,calls,query}=app;
    if(action==='malformed'){
      session.draft='Suggest an edit.';
      await session.review();
      await session.send();
      assert.equal(session.history[0].answer,'NOTE_UPDATE broken');
    }else{
      assert.equal(session.proposal.text,proposedNote);
      if(action==='discard')session.discard();
      if(action==='scope'){app.replaceMatch();await session.refresh();}
      if(action==='provider')await session.open(query,'opus');
      if(action==='filter')await session.open({...query,range:'week'});
    }
    assert.equal(session.noteChange,undefined);
    await session.apply();
    await session.undo();
    assert.deepEqual(edits(calls),[]);
    session.draft='Next question.';
    await session.review();
    await session.send();
    const history=calls.filter(c=>c.command==='project_send').at(-1).args.data.history;
    assert.deepEqual(history,[]);
    assert.doesNotMatch(JSON.stringify(calls),/onerror|NOTE_UPDATE/);
  }
});

test('discarding another suggestion keeps one Undo, limited to the applied revision and scope',async()=>{
  for(const later of ['undo','edit','scope']){
    const app=await projectSession(({text})=>({answer:'Echo '+text+' in other words.',proposal:text+'\nNew'}));
    const {session,editor,calls}=app;
    for(const question of ['First','Second']){
      session.draft=question;
      await session.review();
      await session.send();
      if(question==='First')await session.apply();
    }
    assert.equal(session.proposal.text,'Second\nNew');
    session.discard();
    assert.equal(session.noteChange.undo,true);
    assert.equal(session.noteChange.text,'Local note');
    assert.deepEqual(calls.filter(c=>c.command==='project_send').map(c=>c.args.data.history),[[],[]]);
    assert.doesNotMatch(session.prompt,/Echo|Second/);
    if(later==='edit'){
      editor.type('More recent');
      await editor.flush();
      await session.refresh();
      assert.equal(session.canReplace,false);
    }
    if(later==='scope'){
      app.replaceMatch();
      await session.refresh();
      assert.equal(session.noteChange,undefined);
    }
    await session.undo();
    assert.equal(editor.draft,later==='undo'?'Local note':later==='edit'?'More recent':'First\nNew');
  }
});

test('lost Apply and Undo confirmations verify the exact saved revision without a second write',async()=>{
  for(const initial of ['','Local note']){
    const {session,editor,calls,loseConfirmation}=await suggestion(initial);
    for(const action of ['apply','undo']){
      const before=calls.length, change=session.noteChange;
      loseConfirmation();
      await session[action]();
      const notes=calls.slice(before).filter(c=>c.command==='project_note');
      assert.equal(notes.length,2);
      assert.deepEqual(notes[1].args,{target:noteTarget,edit:null});
      assert.equal(editor.note.revision,change.base.revision+1);
      assert.equal(editor.draft,change.text);
      assert.equal(editor.dirty,false);
      assert.equal(await editor.flushForExit(),true);
      assert.equal(session.noteChange?.undo,action==='apply'?true:undefined);
    }
    assert.equal(editor.draft,initial);
    assert.equal(edits(calls).length,2);
    assert.equal(calls.filter(c=>c.command==='project_send').length,1);
  }
});

test('uncertain Apply and Undo block close and autosave until a read succeeds, preserving concurrent typing',async()=>{
  for(const action of ['apply','undo'])for(const typing of [false,true]){
    const app=await suggestion();
    const {session,editor,calls}=app;
    if(action==='undo')await session.apply();
    const wait=deferred(), change=session.noteChange;
    app.loseConfirmation(true);
    app.delayWrite(wait.promise);
    const writing=session[action]();
    if(typing)editor.type('Still typing');
    wait.resolve();
    await writing;
    assert.ok(editor.needsCheck && editor.error && editor.dirty);
    assert.equal(editor.draft,typing?'Still typing':change.base.text);
    assert.equal(await editor.flushForExit(),false);
    assert.equal(await editor.flush(),false);
    session.discard();
    assert.equal(session.noteChange,change);
    assert.equal(session.canReplace,false);
    assert.equal(session.ready,false);
    if(typing)editor.type('Latest typing');
    await session.recheck();
    assert.equal(editor.needsCheck,false);
    assert.equal(editor.note.text,change.text);
    assert.equal(editor.draft,typing?'Latest typing':change.text);
    assert.equal(editor.comparing,typing);
    assert.equal(await editor.flushForExit(),!typing);
    assert.equal(session.noteChange?.undo,action==='apply'?true:undefined);
    assert.equal(edits(calls).length,action==='apply'?1:2);
    assert.equal(calls.filter(c=>c.command==='project_send').length,1);
  }
});

test('matching replacement text on a newer revision cannot confirm a lost write',async()=>{
  const {session,editor,loseConfirmation,external,calls}=await suggestion();
  loseConfirmation(true);
  await session.apply();
  external(proposedNote);
  await session.recheck();
  assert.equal(editor.note.revision,3);
  assert.equal(editor.comparing,true);
  assert.equal(editor.draft,'Local note');
  assert.equal(session.proposal.text,proposedNote);
  assert.equal(session.canReplace,false);
  await session.undo();
  assert.equal(edits(calls).length,1);
});

test('typing during a reply keeps the reviewed original and the proposal for manual reconciliation',async()=>{
  const reply=deferred(),sent=deferred();
  const {session,editor,calls}=await projectSession(()=>{sent.resolve();return reply.promise;});
  session.draft='Update?';
  await session.review();
  const pending=session.send();
  await sent.promise;
  editor.type('Newer local note');
  await editor.flush();
  reply.resolve({answer:'Suggestion',proposal:proposedNote});
  await pending;
  assert.equal(session.proposal.base.text,'Local note');
  assert.equal(session.proposal.text,proposedNote);
  assert.equal(session.canReplace,false);
  await session.apply();
  assert.equal(editor.draft,'Newer local note');
  assert.deepEqual(edits(calls).map(e=>e.text),['Newer local note']);
});

test('typing during Apply and Undo survives the write, blocks close and requires an explicit choice',async()=>{
  for(const action of ['apply','undo']){
    const {session,editor,calls,delayWrite}=await suggestion();
    if(action==='undo')await session.apply();
    const wait=deferred();
    delayWrite(wait.promise);
    const writing=session[action]();
    const exiting=editor.flushForExit();
    editor.type('Still editing');
    await session[action]();
    wait.resolve();
    await writing;
    assert.equal(await exiting,false);
    assert.equal(editor.draft,'Still editing');
    assert.equal(editor.note.text,action==='apply'?proposedNote:'Local note');
    assert.equal(editor.comparing,true);
    assert.equal(await editor.flush(),false);
    assert.equal(edits(calls).length,action==='apply'?1:2);
    assert.equal(calls.filter(c=>c.command==='project_send').length,1);
  }
});

test('a change of scope during Apply refreshes the saved note without carrying Undo or the reply across',async()=>{
  const {session,editor,calls,delayWrite,query}=await suggestion();
  const wait=deferred();
  delayWrite(wait.promise);
  const applying=session.apply();
  await session.open({...query,range:'week'});
  wait.resolve();
  await applying;
  assert.equal(session.noteChange,undefined);
  assert.equal(session.history.length,0);
  assert.equal(editor.draft,proposedNote);
  assert.equal(session.staleNote,false);
  await session.undo();
  assert.equal(edits(calls).length,1);
});

test('a failed Apply with concurrent typing preserves the draft and proposal for comparison',async()=>{
  const {session,editor,calls,delayWrite}=await suggestion();
  const wait=deferred();
  delayWrite(wait.promise);
  const applying=session.apply();
  editor.type('Typed while waiting');
  wait.reject(new Error('offline'));
  await applying;
  assert.equal(await editor.flushForExit(),false);
  assert.equal(editor.draft,'Typed while waiting');
  assert.equal(session.proposal.text,proposedNote);
  assert.equal(session.canReplace,false);
  await editor.load(undefined,editor.draft);
  assert.equal(editor.note.text,'Local note');
  assert.equal(editor.comparing,true);
  assert.equal(edits(calls).length,1);
});

test('failed changes can retry, but external revisions invalidate both Apply and Undo',async()=>{
  for(const action of ['apply','undo']){
    const app=await suggestion();
    const {editor,session,calls}=app;
    if(action==='undo')await session.apply();
    const expected=session.noteChange;
    const failed=deferred();
    app.delayWrite(failed.promise);
    const writing=session[action]();
    failed.reject(new Error('offline'));
    await writing;
    assert.equal(session.noteChange,expected);
    assert.equal(editor.draft,expected.base.text);
    assert.equal(session.canReplace,true);
    app.external('External save');
    await session[action]();
    assert.equal(session.canReplace,false);
    assert.equal(editor.note.text,'External save');
    assert.equal(editor.draft,expected.base.text);
    assert.equal(editor.comparing,true);
    assert.equal(await editor.flushForExit(),false);
    editor.comparing=false;
    editor.type(editor.note.text);
    await session.refresh();
    assert.equal(session.noteChange,expected);
    assert.equal(session.canReplace,false);
    const attempts=edits(calls).length;
    await session[action]();
    assert.equal(edits(calls).length,attempts);
    assert.equal(editor.draft,'External save');
    assert.equal(calls.filter(c=>c.command==='project_send').length,1);
  }
});

test('a paid reply survives a failed preview but is hidden until the same scope is verified',async()=>{
  for(const changed of [false,true]){
    const app=await projectSession(()=>({answer:'Keep the successful reply'}));
    const {session,calls}=app;
    session.draft='Do the checks pass?';
    await session.review();
    app.failNext();
    await session.send();
    assert.equal(session.history.length,0);
    assert.equal(session.preview,undefined);
    assert.equal(session.canSend,false);
    await session.send();
    if(changed)app.replaceMatch();
    await session.refresh();
    assert.equal(session.history.length,changed?0:1);
    if(changed)assert.doesNotMatch(session.prompt,/successful reply/);
    else assert.equal(session.history[0].answer,'Keep the successful reply');
    assert.equal(calls.filter(c=>c.command==='project_send').length,1);
    session.draft='Unsent question';
    app.failNext();
    await session.refresh();
    await session.refresh();
    assert.equal(session.draft,'Unsent question');
    assert.equal(session.canSend,false);
  }
});

test('a completed autosave supersedes an older in-flight preview without reusing its review',async()=>{
  const app=await projectSession(()=>({answer:'unused'}));
  const {session,editor,calls}=app;
  session.draft='Review?';
  await session.review();
  assert.equal(session.canSend,true);
  const delayed=deferred();
  app.pauseNext(delayed.promise);
  const earlier=session.refresh();
  editor.type('Second revision');
  await editor.flush();
  session.noteChanged();
  editor.type('Third revision');
  await editor.flush();
  session.noteChanged();
  delayed.resolve();
  await earlier;
  assert.match(session.prompt,/Third revision/);
  assert.equal(session.staleNote,false);
  assert.equal(session.canSend,false);
  assert.equal(calls.filter(c=>c.command==='project_preview').length,3);
  assert.equal(calls.some(c=>c.command==='project_send'),false);
});

test('extractive reports need review, stay local until included, and can be removed',async()=>{
  const {session,calls}=await projectSession(()=>({answer:'A reported result'}));
  const raw='Private background. The export passed. Separate confidential detail.';
  assert.throws(()=>ui.outcomeSummary('This passed.'));
  assert.throws(()=>ui.outcomeSummary('The export passed. '+'é'.repeat(6000)));
  assert.throws(()=>ui.outcomeSummary('Question only. More questions.'));
  session.summarize('unknown',raw);
  assert.equal(session.candidate,undefined);
  session.summarize('one',raw);
  assert.deepEqual(session.candidate,{handle:'one',text:'The export passed.'});
  assert.doesNotMatch(JSON.stringify(calls),/export passed/);
  assert.equal(session.evidence.size,0);
  await session.include('one',true);
  assert.match(session.preview.context,/The export passed/);
  session.draft='Check?';
  await session.review();
  session.draft='Changed question';
  await session.send();
  assert.equal(calls.some(c=>c.command==='project_send'),false);
  await session.review();
  await session.send();
  assert.equal(calls.filter(c=>c.command==='project_send').length,1);
  assert.deepEqual(calls.find(c=>c.command==='project_send').args.data.evidence,{one:'The export passed.'});
  assert.doesNotMatch(JSON.stringify(calls),/Private background|confidential detail/);
  assert.equal(session.history.length,1);
  await session.include('one',false);
  assert.doesNotMatch(session.preview.context,/export passed|reported result/);
  assert.equal(session.history.length,0);
});

test('Stop and changes of project, provider, filters or refreshed matches discard late replies', async()=>{
  for(const action of ['stop','project','provider','filter','refresh']){
    const sent=deferred(),reply=deferred();
    const {session,query,calls,replaceMatch}=await projectSession(()=>{sent.resolve();return reply.promise;});
    session.summarize('one','Background. Check passed.');
    await session.include('one',true);
    session.draft='Progress?';
    await session.review();
    const pending=session.send();
    await sent.promise;
    if(action==='stop')session.stop();
    if(action==='project')session.dispose();
    if(action==='provider')await session.open(query,'opus');
    if(action==='filter')await session.open({...query,range:'week'});
    if(action==='refresh'){replaceMatch();await session.refresh();}
    reply.resolve({answer:'Stale answer',proposal:proposedNote});
    await pending;
    assert.equal(calls.filter(c=>c.command==='chat_cancel').length,1);
    assert.equal(session.noteChange,undefined);
    assert.equal(session.history.length,0);
    assert.equal(session.canSend,false);
    if(action!=='stop')assert.equal(session.evidence.size,0);
    if(action==='project'){
      const next=await projectSession(()=>({answer:'new'}),{...noteTarget,key:'other',membership:'other'});
      assert.equal(next.session.history.length,0);
      assert.equal(next.session.draft,'');
    }
  }
});

test('an edit after review, an oversized question and blocked coverage all require a new review', async()=>{
  const {session,editor,calls,block}=await projectSession(()=>({answer:'unused'}));
  session.draft='Review?';
  await session.review();
  editor.type('New local note');
  await editor.flush();
  await session.send();
  assert.equal(session.staleNote,true);
  await session.refresh();
  assert.match(session.prompt,/New local note/);
  assert.equal(session.canSend,false);
  session.draft='é'.repeat(8001);
  await session.review();
  assert.equal(session.canSend,false);
  session.draft='Short';
  block();
  await session.refresh();
  await session.review();
  await session.send();
  assert.equal(calls.some(c=>c.command==='project_send'),false);
});

test('offline edits flush in order, including typing while a write is pending, without calling an agent', async () => {
  const calls=[];
  let release;
  const block=new Promise(resolve=>{release=resolve;});
  const editor=new ui.NoteEditor(noteTarget,async (command,{target,edit})=>{
    calls.push({command,target,edit});
    if(!edit)return readNote();
    if(!edit.revision)await block;
    return readNote(edit.text,edit.revision+1);
  },()=>{});
  await editor.load();
  editor.type('first');
  const flushing=editor.flush();
  editor.type('first plus more');
  assert.equal(editor.flush(),flushing);
  assert.equal(calls.length,2);
  release();
  assert.equal(await flushing,true);
  assert.equal(editor.draft,'first plus more');
  assert.equal(editor.dirty,false);
  assert.equal(editor.note.revision,2);
  assert.deepEqual(calls.map(c=>c.edit?.revision),[undefined,0,1]);
  assert.ok(calls.every(c=>c.command==='project_note' && c.target===noteTarget));
});

test('a failed autosave leaves the draft intact for a retry or explicit comparison', async () => {
  let fail=true, writes=0;
  const editor=new ui.NoteEditor(noteTarget,async (_command,{edit})=>{
    if(!edit)return readNote('saved',1);
    writes++;
    if(fail)throw new Error('synthetic command failure');
    return readNote(edit.text,edit.revision+1);
  },()=>{});
  await editor.load();
  editor.type('draft');
  await new Promise(resolve=>setTimeout(resolve,500));
  assert.equal(writes,1);
  assert.equal(editor.draft,'draft');
  assert.equal(editor.note.text,'saved');
  assert.ok(editor.error && editor.dirty);
  fail=false;
  assert.equal(await editor.flush(),true);
  assert.equal(editor.note.text,'draft');
  assert.equal(editor.error,'');
  await editor.load(undefined,'recovered');
  assert.ok(editor.comparing);
  assert.equal(await editor.flush(),false);
  assert.equal(writes,2);
  assert.equal(editor.draft,'recovered');
  assert.equal(editor.note.text,'saved');
});

test('parked drafts remain copyable after a split, isolated to their profile and never auto-attached', async () => {
  const drafts=new ui.NoteDrafts();
  drafts.park(noteTarget,'Orbit','old draft');
  drafts.park({...noteTarget,scope:'other'},'Orbit','other account');
  const split={...noteTarget,membership:'split'};
  const editor=new ui.NoteEditor(split,async()=>readNote('current',4),()=>{});
  await editor.load();
  assert.equal(editor.draft,'current');
  assert.equal(editor.dirty,false);
  assert.deepEqual(drafts.list(split.scope).map(d=>d.text),['old draft']);
  drafts.saved(split,'old draft');
  assert.equal(drafts.list(noteTarget.scope).length,1);
  drafts.saved(noteTarget,'old draft');
  assert.equal(drafts.list(noteTarget.scope).length,0);
  assert.equal(drafts.list('other')[0].text,'other account');
});

test('native close waits for the current text and never accepts an uncertain revert after failure', async () => {
  for(const latest of ['updated','original']) {
    let reject, writes=0, failed=false;
    const pending=new Promise((_resolve,fail)=>{reject=fail;});
    const editor=new ui.NoteEditor(noteTarget,async (_command,{edit})=>{
      if(!edit){
        if(failed)throw new Error('failed comparison');
        return readNote('original',1);
      }
      if(++writes===1)return pending;
      return readNote(edit.text,2);
    },()=>{});
    await editor.load();
    editor.type('earlier');
    void editor.flush();
    editor.type(latest);
    const exiting=editor.flushForExit();
    reject(new Error('lost response'));
    assert.equal(await exiting,false);
    assert.ok(editor.dirty && editor.error);
    assert.equal(editor.draft,latest);
    assert.equal(await editor.flushForExit(),false);
    assert.equal(writes,1);
    failed=true;
    await editor.load(undefined,editor.draft);
    assert.equal(editor.draft,latest);
    assert.equal(await editor.flush(),true);
    assert.equal(editor.note.text,latest);
    assert.equal(editor.dirty,false);
    assert.equal(await editor.flushForExit(),true);
    assert.equal(writes,2);
  }
});

test('native quit drains a pending autosave and the edit made during it', async () => {
  let release;
  const pending=new Promise(resolve=>{release=resolve;});
  const writes=[];
  const editor=new ui.NoteEditor(noteTarget,async (_command,{edit})=>{
    if(!edit)return readNote();
    writes.push(edit.text);
    if(!edit.revision)await pending;
    return readNote(edit.text,edit.revision+1);
  },()=>{});
  await editor.load();
  editor.type('first');
  const exiting=editor.flushForExit();
  editor.type('last');
  release();
  assert.equal(await exiting,true);
  assert.deepEqual(writes,['first','last']);
  assert.equal(editor.note.text,'last');
});

test('discarding an old profile prevents its in-flight load from replacing the new editor', async () => {
  let finish;
  const waiting=new Promise(resolve=>{finish=resolve;});
  const old=new ui.NoteEditor(noteTarget,()=>waiting,()=>{});
  const pending=old.load();
  old.dispose();
  finish(readNote('old profile',1));
  await pending;
  assert.equal(old.note,null);
  assert.equal(old.draft,'');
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
