import { test } from 'node:test';
import assert from 'node:assert/strict';
import { highlight, escapeHtml, moveFirst, toggle, createWriter, relativeAge } from '../src/helpers.mjs';

test('highlight covers overlapping literal terms and escapes source markup', () => {
  assert.equal(highlight('<fix&FIX>', 'fi fix'), '&lt;<mark>fix</mark>&amp;<mark>FIX</mark>&gt;');
  assert.equal(highlight('A.b <tag>', '.b'), 'A<mark>.b</mark> &lt;tag&gt;');
  assert.equal(highlight('abcde', 'abc cde'), '<mark>abcde</mark>');
  assert.equal(escapeHtml('"\'><&'), '&quot;&#39;&gt;&lt;&amp;');
});

test('recents remain ordered, unique and bounded', () => {
  assert.deepEqual(moveFirst(['a', 'b', 'c'], 'b', 2), ['b', 'a']);
  assert.deepEqual(toggle(['a', 'b'], 'a'), ['b']);
  assert.deepEqual(toggle(['a'], 'b'), ['a', 'b']);
});

test('writes keep their original profile and serialize past a failed write', async () => {
  const calls = [];
  let resume;
  const wait = new Promise(resolve => { resume = resolve; });
  const write = createWriter(async (scope, prefs) => {
    calls.push([scope, prefs]);
    if (scope === 'old') { await wait; throw new Error('switched'); }
  });
  const a = write('old', 'one');
  const caught = assert.rejects(a, /switched/);
  const b = write('new', 'two');
  await Promise.resolve();
  assert.deepEqual(calls, [['old', 'one']]);
  resume();
  await Promise.all([caught, b]);
  assert.deepEqual(calls, [['old', 'one'], ['new', 'two']]);
});

test('activity handles absent, future and recent timestamps', () => {
  const now = 1000 * 3600 * 96;
  assert.equal(relativeAge(0, now), '—');
  assert.equal(relativeAge(now + 1000, now), 'Just now');
  assert.equal(relativeAge(now - 1000 * 60 * 13, now), '13m ago');
  assert.equal(relativeAge(now - 1000 * 3600 * 30, now), 'Yesterday');
  assert.equal(relativeAge(0, now, true), '—');
  assert.equal(relativeAge(now, now, true), 'now');
  assert.equal(relativeAge(now - 1000 * 60 * 13, now, true), '13m');
  assert.equal(relativeAge(now - 1000 * 3600 * 2, now, true), '2h');
  assert.equal(relativeAge(now - 1000 * 3600 * 30, now, true), '1d');
  assert.equal(relativeAge(now - 1000 * 3600 * 72, now, true), '3d');
});
