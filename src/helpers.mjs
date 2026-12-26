const entities = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
export const escapeHtml = value => String(value ?? '').replace(/[&<>"']/g, char => entities[char]);

export function highlight(value, query) {
  const words = [...new Set(query.trim().split(/\s+/).filter(Boolean))];
  if (!words.length) return escapeHtml(value);
  const ranges = [];
  for (const word of words) {
    const literal = Array.from(word, char => /[.*+?^$(){}|[\]\\]/.test(char) ? '\\' + char : char).join('');
    const re = new RegExp(literal, 'giu');
    for (const match of value.matchAll(re)) ranges.push([match.index, match.index + match[0].length]);
  }
  if (!ranges.length) return escapeHtml(value);
  ranges.sort((a, b) => a[0] - b[0]);
  const merged = [];
  for (const [start, end] of ranges) {
    const last = merged.at(-1);
    if (last && last[1] >= start) last[1] = Math.max(end, last[1]);
    else merged.push([start, end]);
  }
  let html = '', pos = 0;
  for (const [start, end] of merged) {
    html += escapeHtml(value.slice(pos, start)) + '<mark>' + escapeHtml(value.slice(start, end)) + '</mark>';
    pos = end;
  }
  return html + escapeHtml(value.slice(pos));
}

export const moveFirst = (items, value, limit) => [value, ...items.filter(item => item !== value)].slice(0, limit);
export const toggle = (items, value) => items.includes(value) ? items.filter(item => item !== value) : [...items, value];

export function createWriter(save) {
  let tail = Promise.resolve();
  return (scope, snapshot) => {
    const pending = tail.then(() => save(scope, snapshot));
    tail = pending.catch(() => {});
    return pending;
  };
}

export function relativeAge(updated, now = Date.now(), short = false) {
  if (!updated || !Number.isFinite(updated)) return '—';
  const minutes = Math.floor((now - updated) / 60000);
  if (minutes < 1) return short ? 'now' : 'Just now';
  const suffix = short ? '' : ' ago';
  if (minutes < 60) return minutes + 'm' + suffix;
  if (minutes < 1440) return Math.floor(minutes / 60) + 'h' + suffix;
  if (!short && minutes < 2880) return 'Yesterday';
  return Math.floor(minutes / 1440) + 'd' + suffix;
}
