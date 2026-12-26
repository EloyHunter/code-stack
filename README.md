# Code Stack

Find a Claude Code or Codex conversation by project, branch or title and open it in the original desktop app. Code Stack keeps a local index so you can search across both apps without uploading your conversation history.

**Version 0.3.2** adds activity indicators and a watch list to the Map. Hover over a circle to see the thread title, or watch a thread to follow its progress while you work elsewhere.

The desktop app uses Tauri 2, Rust, TypeScript and SQLite. The build instructions below cover Apple silicon Macs. Windows native opening is disabled and Windows agent execution awaits verification. Optional [agent chat](#discuss-with-codex-or-opus) sends messages to the provider you choose.

## Build and launch on macOS

From the checkout root, use Python 3.9+, Git, a Vite-compatible Node.js version (20.19+ on Node 20, or 22.12+), npm, a stable Rust toolchain with `rustfmt` and the Xcode Command Line Tools. The gate uses local dependency caches. On a fresh machine with empty caches, fetch the locked dependencies before running it.

```sh
npm ci --no-audit --no-fund
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
```

With the caches populated, build and verify the release bundle.

```sh
python3 tool/gate.py --prepare --require-app --release
```

The gate ad hoc signs the application and disk image for local use. Open `src-tauri/target/release/bundle/macos/Code Stack.app` directly, or open `src-tauri/target/release/bundle/dmg/Code Stack.dmg` and copy Code Stack to Applications. If the build is on a removable disk, run the copy in Applications on your Mac’s internal drive. These paths assume the default Cargo target directory.

## Find a conversation

In **All projects**, use **Projects**, **Threads** or **Map** above the list. **Projects** groups conversations into expandable rows. **Threads** shows one list across projects. Switching preserves filters and sorting. Code Stack remembers the layout for your current profiles. Search always shows matching threads, and clearing the query restores the chosen layout.

In **Threads**, the title comes first, followed by the project, a small app icon and the time since the last update. Filtering to one app hides its repeated icon. Hover for the full destination or choose **Thread details** from the row menu. Search results also show the branch when available. For tighter spacing, choose **Appearance → Compact rows**.

**Map**, added in 0.3.0, shows one circle per active conversation, colored and grouped by project. Choose **Today**, **Yesterday**, **3 days**, **Week** or **Month**. These are local calendar days, and Month covers 30 days including today. Lines connect conversations when an app records that one started or forked from another. More lines make a circle larger, and connected conversations outside the range appear faded. Small circles beside a conversation are its Claude side chats and scheduled tasks. All runs of one scheduled task in the range share one small circle with their number, attached to the conversation the task reports to. If that conversation is not visible, its runs and side chats appear as ordinary circles. Select a circle for its connections and an **Open** button, or a scheduled task for its runs. With the keyboard, use the arrow keys, Home and End to move, Return to open (or to select a scheduled task) and Escape to clear the selection. The app filter, hidden projects and other filters apply (side chats and scheduled runs follow the conversation they belong to), except **Last activity**, which the range replaces. A large map shows the 300 most recent conversations and says so.

In **0.3.2**, hover or focus a circle to see its full title and activity. A dashed ring indicates work in progress. A check stays for ten minutes after a confirmed finish. The blue unread dot follows read status independently. A scheduled task shows activity for its latest listed run. Select **Watch** in the details of a conversation or an individual run to keep its full title and state at the bottom of the Map across ranges and filters. Code Stack can notify you when a watched turn finishes while you’re in another view or app. Watches apply to this session, up to 24 conversations, and clear when you change profiles or clear the cache.

Activity uses local metadata. Codex reports lifecycle event types and may provide a scoped read receipt. Incomplete, compressed or stale records can leave status unavailable. Claude activity uses paired session markers. Code Stack must observe the completed-turn counter advance to confirm a finish. The last focus time can suggest an unread result, shown as **Possibly unread**. Hovering or focusing a circle leaves the provider’s read state untouched. While Code Stack is open in the background, a watched finish can trigger a generic notification on macOS or request attention on Windows. Select a watched title when its circle or scheduled task is visible to find it on the Map.

Each refresh records the local day of a conversation’s latest activity. A conversation continued today therefore stays in Yesterday if Code Stack indexed it yesterday. This history starts with 0.3.0. **Rebuild index** keeps it and **Clear cache** removes it.

**Last activity** orders individual threads by their latest update. In **Projects**, it orders projects by their newest visible matching conversation, with empty projects last. Pins remain visible in Browse and can be selected using the Pinned filter.

Browse expandable projects or search by project, path, title, branch, alias or tag. Use the app filters and save a view to reuse its query and filters. Use the sidebar’s **Source status** panel to see indexed coverage or refresh.

| Action | Shortcut |
| --- | --- |
| Focus or select search | ⌘K |
| Refresh the index | ⌘R |
| Toggle Quick Launch while Code Stack has focus | ⌥Space |
| Move through conversations | ↑ or ↓ |
| Open the selected conversation | Return |
| Clear search or dismiss Quick Launch | Escape |

Closing the last window quits Code Stack. To open Quick Launch on its own, run the bundle executable with `--quick-launch`. Escape exits that standalone launch.

```sh
"./src-tauri/target/release/bundle/macos/Code Stack.app/Contents/MacOS/code-stack" --quick-launch
```

Native opening on macOS requires the `ChatGPT.app` or `Claude.app` bundle in Applications, with its expected bundle identifier and link scheme. It was tested with Codex **26.1218.51550** and Claude Desktop **19.39161.7**. Other versions open with an "untested" note. Code Stack rechecks the selected profile and conversation before asking macOS to open it. Native navigation can update recency in the original app. If opening fails, use **Copy title** to search in the original app. For an archived conversation, look in that app’s archive.

## Discuss with Codex or Opus

Chat requires at least one verified desktop profile for scoped history. Sign in to the selected provider’s local CLI with your subscription account. Use the same account as in the desktop app. Code Stack checks CLI sign-in separately and cannot verify that the accounts match. If prompted, copy the sign-in command into your terminal, then return and recheck. Sending requires a ready provider.

Open the chat panel beside search, choose **Codex** or **Opus**, and start a thread or reopen one from history. **Send** or Enter shares your draft and recent thread messages with the selected provider, which may process them remotely and consume subscription quota. Shift+Enter adds a line. To resize the docked panel by keyboard, focus its divider and press the left or right arrow.

For Codex, **CLI default** leaves model choice to the local CLI and is available when the cache has no usable list. Once Codex is ready, **Refresh models** rereads `~/.codex/models_cache.json` and shows validated IDs for models with `list` visibility. If a saved model becomes unavailable, refresh the list and choose an available model or **CLI default** before sending. Code Stack saves the choice for the current combination of verified profiles. Claude uses the fixed **Opus (latest)** alias.

For an overview, enable **Workspace** or choose the recent-projects suggestion. Both prepare an attachment for inspection before you send. It contains only project display names, conversation counts and activity dates for active, visible indexed projects in the current scope. Code Stack redacts verbatim echoes of the full attachment. A reply can still mention individual details, which are saved with the thread and can reach another provider if you switch and send again.

Use **Stop** to cancel a pending reply and history to archive or restore chats. Code Stack requests a restricted discussion mode from the CLI. Managed CLI policies, including administrator-configured hooks, still apply, as do the provider’s data retention policies.

## Local data

Code Stack reads provider metadata for verified local profiles and writes only to its own app data. It uses Codex’s conversation name for titles and shows an untitled label if the name is empty. Older Codex conversations without verified ownership are excluded. Saved views, pins, aliases, tags and project links are scoped to the currently verified combination of profiles.

On macOS, automatic scans skip project-folder and Codex conversation-file checks under `/Volumes`, including paths that reach it through symlinks. **Source status** counts skipped Codex conversation-file checks. If automatic grouping lacks a verified project folder on an external volume, use **Link projects…** from the project menu. Explicitly opening a conversation on an external drive can still show a macOS permission dialog. Existing macOS permissions apply.

On macOS, Code Stack stores `metadata-v1.sqlite` and `preferences-v1.sqlite`, alongside the separate `chats-v1.sqlite` for Code Stack chat history, under `~/Library/Application Support/local.codestack.dashboard/`. Chat history stores successful user and assistant messages, including which provider answered. An attachment marker records when workspace context was sent. The attached summary itself is discarded. Index maintenance leaves settings and chat history intact.

- **Refresh** updates the index from available sources.
- **Rebuild index** rereads and reindexes the metadata for the available profiles.
- **Clear cache** removes cached metadata for every profile on this computer. Use **Refresh** to repopulate it, or reopen Code Stack to refresh on startup.

## Project references

- [Architecture and data boundaries](Plans/001-implementation-plan.md)
- [Offline design prototypes](Plans/002-design-spike.md) with fictional projects and conversations
- [Native link compatibility](Plans/003-phase-1-compatibility.md)
- [Implementation and testing](Plans/004-implementation.md)
- [Agent chat](Plans/005-agent-chat.md)
- [Map activity and watching](Plans/006-map-view.md)
- [Contributor guide for coding agents](AGENTS.md)

## Worktrees

Use the main checkout for the baseline. From that checkout, inspect existing branches and worktrees first.

```sh
git status --short --branch
git worktree list
```

For a new approved task, choose a free name. For example, this creates a separate checkout from local `main` for a new adapter task.

```sh
git worktree add -b work/adapter .worktrees/adapter main
```

Open the task checkout as the workspace for that work. Keep private evidence in its ignored `.local/` folder. Never commit provider data, session exports or credentials.

## Verification

Run the gate from the checkout root with dependencies installed and cached.

| Host | Repository gate | Require the app |
| --- | --- | --- |
| macOS | `python3 tool/gate.py` | `python3 tool/gate.py --require-app` |
| Windows | `py -3 tool/gate.py` | `py -3 tool/gate.py --require-app` |

Each run writes a separate log to `.local/gate/`. Exit zero covers the reported checks. The gate checks the agent guides, the first three project notes, prototypes and Git whitespace. With the app present, it also runs TypeScript checks, frontend tests and build, Rust formatting checks, and locked offline Rust tests and debug build. Use `--prepare` to regenerate icons, install cached npm dependencies and format Rust before those checks.

Native verification runs separately on each target OS. Record the installed versions, profile scope, expected and observed destinations and skipped cases using disposable data or redacted references. See the [implementation record](Plans/004-implementation.md) and [compatibility matrix](Plans/003-phase-1-compatibility.md).
