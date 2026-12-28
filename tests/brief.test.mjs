import { before, test } from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

let brief;
before(async () => {
  const entry = fileURLToPath(new URL('../src/brief-model.ts', import.meta.url));
  const output = await build({configFile:false, logLevel:'silent', build:{write:false,
    lib:{entry, formats:['es'], fileName:'brief'}, minify:false}});
  const [bundle] = Array.isArray(output) ? output : [output];
  const code = bundle.output.find(file => file.type === 'chunk' && file.isEntry).code;
  brief = await import('data:text/javascript;base64,' + Buffer.from(code).toString('base64'));
});

const row = {key:'a'.repeat(64), title:'Prepare release', provider:'codex', project:'River',
  projectKey:'project-one', path:'/private/path', branch:'work/release', updated:1700000000000,
  reason:'private reason', transcript:'private transcript'};
const child = {...row, key:'b'.repeat(64), branch:'child'};
const peer = {...row, key:'c'.repeat(64), projectKey:'other-app', provider:'claude', branch:'peer'};
const foreign = {...row, key:'d'.repeat(64), projectKey:'other-project', branch:'foreign'};
const factory = {root:'/private/vault', hubs:{group:'Landscape', another:'River'}};
const note = {text:'Saved draft', id:'private id', updated:1700000000000, revision:2};
const vault = {where:'Hub detail', current:'Current record', waiting:'Check docs', updated:'2026-12-20'};
function input() {
  const page = {scope:'synthetic', results:[row, child, peer, foreign], projects:[],
    notes:{'project-one':'group','other-app':'group','other-project':'another'}, noted:['group'],
    map:{links:[{parent:row.key,child:child.key,kind:'sidebar'}], schedules:[], faded:[]}};
  return {row, page, flags:{[row.key]:'Private decision'}, watches:[], activity:{}};
}
const draft = (value=input(), invoke=async command => assert.fail(command)) =>
  new brief.BriefDraft(value, factory, invoke);

test('handover starts with just selected metadata and no implicit reads, even with a linked hub and note', async () => {
  const calls = [];
  const session = draft(input(), async (command,args) => {
    calls.push([command,args]);
    return command === 'project_note' ? {note,choices:[]} : vault;
  });
  const text = session.compose({});
  for (const part of ['River','Codex','Prepare release','work/release']) assert.ok(text.includes(part));
  assert.doesNotMatch(text,/private|group|synthetic|project-one|a{64}|Claude|child|foreign|Landscape/i);
  assert.deepEqual(calls,[]);
  await session.loadNote();
  await session.loadVault();
  assert.deepEqual(calls,[
    ['project_note',{target:{scope:'synthetic',key:'project-one',membership:'group'},edit:null}],
    ['vault_brief',{scope:'synthetic',root:'/private/vault',hub:'Landscape'}]
  ]);
  assert.equal(session.compose({}),text);
  assert.match(session.compose({note:true}),/Saved draft/);
  assert.doesNotMatch(session.compose({note:true}),/Hub detail|Private decision|private id/);
  const chosen = session.compose({vault:true,flag:true,next:'Review the build'});
  for (const part of ['Review the build','Hub detail','Current record','Check docs','2026-12-20','Private decision'])
    assert.ok(chosen.includes(part));
  assert.match(chosen,/reported/i);
  assert.doesNotMatch(chosen,/Saved draft|private\/vault/);
});

test('duplicate titles never create links, expand selection or bypass group membership', () => {
  const value = input();
  value.page.map.links.push({parent:child.key,child:row.key,kind:'sidebar'},
    {parent:row.key,child:'missing',kind:'side'});
  const items = brief.related(value);
  assert.deepEqual(items.map(item=>item.row.key).sort(),[child.key,peer.key]);
  assert.ok(items.find(item=>item.row.key===child.key).reason);
  assert.ok(!items.find(item=>item.row.key===peer.key).reason);
  const text = draft(value).compose({related:[peer.key,peer.key,foreign.key,row.key,'missing']});
  assert.equal(text.split('Prepare release').length-1,2);
  assert.match(text,/Claude/);
  assert.match(text,/peer/);
  assert.doesNotMatch(text,/child|foreign|c{64}/);
});

test('metadata containing local paths or provider identifiers is withheld from the initial Markdown', () => {
  for (const leak of ['/private/build','C:\\private\\build','thread_0123456789abcdef0123456789abcdef',
    '0cb81251-fbc5-4de3-b5a2-0e888803fc33']) {
    const value = input();
    value.row = {...row,project:leak,title:'Review '+leak,branch:leak};
    assert.ok(!draft(value).compose({}).includes(leak));
  }
});

test('owner checks are optional, literal and separate from reported hub text', async () => {
  const where = '- **Works now** in the simulator\n\n**Next** <img src=x> [review](https://invalid.test)';
  const session = draft(input(), async () => ({...vault,where}));
  await session.loadVault();
  const plain = session.compose({vault:true});
  assert.equal(session.compose({vault:true,verified:'  '}),plain);
  assert.doesNotMatch(plain,/Checked by the owner/);
  const text = session.compose({verified:'Gate passed\n# Not a heading',next:'Check docs',vault:true});
  assert.match(text,/## Checked by the owner\n\n    Gate passed\n    # Not a heading/);
  assert.ok(text.indexOf('Gate passed') < text.indexOf('Knowledge Factory · reported'));
  assert.ok(text.includes('- **Works now** in the simulator'));
  assert.ok(!session.compose({}).includes('Gate passed'));
  const display = brief.summaryText(where);
  assert.match(display,/• .*<strong>Works now<\/strong> in the simulator\n\n<strong>Next<\/strong>/);
  assert.doesNotMatch(display,/<img|<a\b/);
  assert.match(display,/&lt;img src=x&gt;/);
});

test('untrusted evidence cannot inject a Markdown heading, active image or raw HTML', async () => {
  const injected = 'fixture\r\n```\n# Forged\n![photo](https://invalid.test)\n<img src=x>';
  const value = input();
  value.row = {...row,title:injected};
  const session = draft(value, async () => ({...vault,current:injected}));
  await session.loadVault();
  const text = session.compose({vault:true});
  assert.match(text,/fixture/);
  assert.match(text,/untrusted/i);
  assert.doesNotMatch(text,/^# Forged|^!\[photo\]|^<img/m);
});

test('selection, project, group, hub, vault and profile changes invalidate a draft, activity updates do not', () => {
  const value = input(), session = draft(value);
  assert.ok(session.matches({...input(),activity:{[row.key]:{state:'working'}}},factory));
  for (const changed of [child,{...row,projectKey:'other-app'}])
    assert.ok(!session.matches({...value,row:changed},factory));
  for (const changed of [{scope:'new'}, {notes:{'project-one':'another'}}])
    assert.ok(!session.matches({...value,page:{...value.page,...changed}},factory));
  assert.ok(!session.matches(value,{...factory,root:'/other'}));
  assert.ok(!session.matches(value,{...factory,hubs:{group:'River'}}));
});

test('a disposed draft drops both late replies and cannot be copied into a new profile', async () => {
  const pending = [];
  const session = draft(input(), () => new Promise(resolve => pending.push(resolve)));
  const reads = [session.loadNote(),session.loadVault()];
  session.dispose();
  pending[0]({note,choices:[]});
  pending[1](vault);
  await Promise.all(reads);
  assert.ok(!session.note && !session.vault);
  assert.equal(session.compose({note:true,vault:true,flag:true}), '');
});

test('an unfiled conversation cannot inherit a note, a hub or unrelated rows by display name', async () => {
  const value = input(), calls = [];
  value.page.notes = {};
  value.page.map = null;
  const session = draft(value, async command => calls.push(command));
  await session.loadNote();
  await session.loadVault();
  assert.deepEqual(calls,[]);
  assert.deepEqual(brief.related(value),[]);
});

test('ambiguous project notes require resolution in the note editor, never a guessed choice', async () => {
  const session = draft(input(), async () => ({note:null,choices:[note,{...note,id:'other'}]}));
  await session.loadNote();
  assert.doesNotMatch(session.compose({note:true}),/Saved draft/);
  assert.ok(session.noteError);
});
