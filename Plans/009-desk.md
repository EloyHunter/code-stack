# Desk

Desk is the starting view in the 0.4.0 local trial. It uses the same local
index and native opening checks as [the rest of the app](001-implementation-plan.md).

## Why

When several projects have agents working in parallel, the hard part is returning to the right piece of work. An explicit wait needs a decision. An unread result might just need a look. A long-running conversation may need to move from Codex to Claude with the branch, next step and evidence intact. The knowledge factory already keeps a record for each project. Let that record travel with the work when the owner wants it to.

## Design and boundaries

1. Make **Desk** the starting view. Keep a single sidebar, search and the existing Projects, Threads, Map, agent, note and launcher workflows. Use a quiet, precise desktop layout, light paper, cool blue accents, fine rules, clearly distinguished agent marks and compact rows. Give the selected thread a readable, integrated detail view. Use the available pane width, including when chat is open. Keep dark mode, keyboard navigation and reduced motion.
2. Surface waiting, working, unread, flagged and watched conversations across both apps. Keep estimates distinct. Use scoped identities and actual recorded links to fold delegated work under its parent. A child that needs attention must be reachable independently. Reveal incomplete coverage, avoid inferring success and leave native read state alone. Keep polling bounded and in the foreground.
3. Bring the selected thread's branch, local flag, watches, project note, related work and exact Open action together. Give project groups an explicit, reversible link to a Knowledge Factory project hub. Read only the selected project summary and the corresponding Waiting on you section on demand. Label these records as reported, retain dates, and keep notes and vault content out of automatic agent inputs and logs.
4. Make a handover that can cross providers. Let the owner select evidence, add a next step, inspect and edit the exact Markdown, then copy it. No automatic sends, hidden prompt, vault writes or model call. Keep drafts temporary and scoped. Keep the existing reviewed project discussion path separate.
5. Retain Tauri, SQLite and the native resolvers. The hard-won profile, project identity, foreground sampling, verified destination and revision checks are worth keeping. Use an isolated app identifier for the trial so a packaged copy can be tried without updating an installed app's database. No migration, install, live Open or provider interaction in verification.

## Trial notes

- **Version 0.4.0** starts on Desk. The [synthetic desktop capture](../docs/screenshots/desk.png) shows a conversation with two generations of agents. A separate identifier keeps the existing application's state intact. The trial reads its own index and preferences. It does not import earlier flags, project notes, watches, saved views or chats.
- The Desk query applies the normal profile, visibility, provider and search rules. It joins recorded edges only when both ends are in the result. The list caps the query at 10,000, initially renders 80 rows with five per project, and samples the newest 48 per provider plus watches and the selection. Signal coverage can be partial. A wait must be explicit. The note editor uses the full underlying filtered Threads scope and keeps its existing preview and Send controls.
- **Knowledge Factory** uses an explicit project membership to hub link. The local reader supports the Factory's exact second-level headings and hub file convention on macOS. It requires a local folder with Projects, Factory and the playbook. It bounds files to 1 MiB and directory enumerations to 4,096 entries. It rejects links and unsupported paths. Comments and ambiguous Markdown underlines can shorten an excerpt. Dates are the hub's frontmatter, which can be older than the text. No general Markdown rendering, background reads, harvesting or writes to the vault.
- **Handover** separates checks recorded by the owner from reported notes. The preview is the clipboard text. Changing the selection, leaving the view or closing details can discard a temporary draft. Check the preview for sensitive information before using it elsewhere.

## Verification

Synthetic tests cover nested and ambiguous links, bounded sampling, saved
tabs, profile and membership changes, late results, escaping, vault file
boundaries and handover opt-ins. Real Tauri interactions, Finder drops,
hardware keyboard and clipboard, actual provider profiles and native
destinations still need separate checks, as do Windows and WebView2. Vault
access is disabled on Windows.
