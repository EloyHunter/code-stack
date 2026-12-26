import { agentName, suggestions } from './chat-model';
import type { AgentId, ChatSession, Message } from './chat-model';
import { escapeHtml as esc, relativeAge } from './helpers.mjs';
import { ic, symbol } from './icons';

export const mark = (agent: AgentId) => symbol(agent === 'opus' ? 'claude' : 'codex');
const labelled = (label: string) => ' aria-label="' + esc(label) + '" title="' + esc(label) + '"';
export function iconButton(action: string, icon: string, label: string, disabled = false) {
  return '<button type="button" class="square" data-chat="' + action + '"' + labelled(label) +
    (disabled ? ' disabled' : '') + '>' + ic(icon) + '</button>';
}

export function destination(chat: ChatSession) {
  if (!chat.available) return '';
  const name = agentName(chat.agent);
  const parts = ['your message'];
  if (chat.context) parts.push('the workspace overview');
  const history = !!chat.thread?.messages.length;
  if (history) parts.push('recent messages from this chat');
  const last = parts.pop()!;
  const items = parts.length ? parts.join(', ') + ' and ' + last : last;
  return name + ' receives ' + items + '.' + (history ? ' Previous replies may contain workspace details.' : '');
}

export function conversation(chat: ChatSession) {
  if (!chat.thread && !chat.pending) {
    return '<div class="chat-welcome"><span class="chat-welcome-mark">' + ic('agent') + '</span>' +
      '<h3>What’s on your mind?</h3><p>Talk through a project, plan your next step, or attach an overview of your workspace.</p>' +
      '<div class="chat-suggestions">' + suggestions.map((s, i) =>
        '<button data-chat="suggest" data-index="' + i + '"' + (i === 0 ? ' title="Fill this question and preview a workspace overview"' : '') + '>' + esc(s) + ic('insert') + '</button>').join('') + '</div></div>';
  }
  return (chat.thread?.messages || []).map(message).join('') + (chat.pending ?
    message({role:'user', agent:chat.pending.agent, text:chat.pending.text, at:0, context:chat.pending.context}) +
    '<article class="chat-msg"><div class="chat-by">' + mark(chat.pending.agent) + agentName(chat.pending.agent) +
    '</div><p class="chat-thinking" role="status"><i></i>' + (chat.pending.stopping ? 'Stopping…' : 'Working on a reply…') + '</p></article>' : '');
}
export function message(m: Message) {
  const user = m.role === 'user';
  return '<article class="chat-msg' + (user ? ' from-user' : '') + '"><div class="chat-by">' +
    (user ? 'You' : mark(m.agent) + agentName(m.agent)) + '</div><div class="chat-prose">' + esc(m.text) +
    '</div>' + (user && m.context ? '<small>' + ic('layers') + 'Workspace overview attached</small>' : '') + '</article>';
}
export function historyView(chat: ChatSession) {
  const items = chat.history.filter(t => t.archived === chat.archived);
  let content = '';
  if (chat.loading) content = '<p class="chat-list-empty" role="status">Reading local chats…</p>';
  else if (!items.length) content = '<p class="chat-list-empty">' + (chat.archived ? 'No archived chats.' : 'Your saved chats will appear here after the first reply.') + '</p>';
  else content = items.map(item => {
    const title = esc(item.title || 'Untitled chat');
    return '<div class="chat-history-row" data-id="' + esc(item.id) + '"><button class="chat-history-open" data-chat="open">' +
      mark(item.agent) + '<span><strong class="ell">' + title + '</strong><small>' + agentName(item.agent) + ' · ' +
      esc(relativeAge(item.updated)) + '</small></span></button>' +
      iconButton('archive', item.archived ? 'restore' : 'archive', (item.archived ? 'Restore ' : 'Archive ') + (item.title || 'chat')) + '</div>';
  }).join('');
  return '<div class="chat-list-tabs" role="group" aria-label="History filter">' + ['Chats', 'Archived'].map((name, i) =>
    '<button data-chat="list-' + i + '" aria-pressed="' + (chat.archived === !!i) + '"' + (chat.loading ? ' disabled' : '') + '>' + name + '</button>').join('') +
    '</div>' + content;
}
