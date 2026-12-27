import { agentName } from './chat-model';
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
  if (chat.side) return (chat.agent === 'opus' ? 'Claude' : 'Codex') +
    ' receives your question, a fresh copy of the saved thread, its status and recent side chat. Uses your CLI account and quota.';
  const parts = ['your message'];
  if (chat.context) parts.push('the workspace overview');
  const history = !!chat.thread?.messages.length;
  if (history) parts.push('recent messages from this chat');
  const last = parts.pop()!;
  const items = parts.length ? parts.join(', ') + ' and ' + last : last;
  return name + ' receives ' + items + '.' + (history ? ' Previous replies may contain workspace details.' : '');
}

export function conversation(chat: ChatSession) {
  if (!chat.thread && !chat.side?.messages.length && !chat.pending) {
    const welcome = chat.side ?
      '<h3>Ask about this thread</h3><p>Check progress without interrupting the original. This side chat stays out of your history.</p>' :
      '<h3>What’s on your mind?</h3><p>Talk through a project, plan your next step, or attach an overview of your workspace.</p>';
    return '<div class="chat-welcome"><span class="chat-welcome-mark">' + ic('agent') + '</span>' +
      welcome + '<div class="chat-suggestions">' + chat.suggestions.map((s, i) =>
        '<button data-chat="suggest" data-index="' + i + '"' + (i === 0 && !chat.side ? ' title="Fill this question and preview a workspace overview"' : '') + '>' + esc(s) + ic('insert') + '</button>').join('') + '</div></div>';
  }
  return (chat.side?.messages ?? chat.thread?.messages ?? []).map(message).join('') + (chat.pending ?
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
