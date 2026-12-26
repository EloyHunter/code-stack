# Native link compatibility

The [native adapter](../src-tauri/src/providers.rs) validates the identifier,
installed application and URL scheme before requesting a handoff on macOS.
These link templates contain placeholders.

| Provider | macOS application | Link format | Tested version |
| --- | --- | --- | --- |
| Codex | ChatGPT.app | `codex://threads/<uuid>` | 26.1218.51550 |
| Claude Code | Claude.app | `claude://code/continue?session=local_<uuid>` | 19.39161.7 |

The tested versions opened the expected conversations in already-running apps.
An untested version can still open with a notice when the bundle and scheme
match. Windows native opening is disabled.

## How to check a destination

Use disposable profiles and conversations. Confirm the selected profile, URL
handler, expected native identifier and visible destination. A successful OS
dispatch alone cannot establish where the app landed. Keep raw identifiers,
titles and paths out of the test report.

Cover a running app, cold start, a thread already open, duplicate titles, linked
worktrees, missing and archived conversations and account changes. Check that
focus and scroll position survive the return to the dashboard. These cases
still need full end-to-end verification. Test Windows separately with WebView2
and keep Windows and WSL identities distinct.
