# Code Stack

Find a Claude Code or Codex conversation by project, branch or title and open it in the original desktop app. Code Stack keeps a local index so you can search across both apps without uploading your conversation history.

**Desk · 0.4.0 local trial** opens on recent work across projects. Select a thread to see its branch, activity and related conversations, or prepare a handover for another agent.

[![Desk with project groups, activity filters and the selected conversation’s details](docs/screenshots/desk.png)](docs/screenshots/desk.png)

**Map** connects Codex sidebar chats to the conversation that created them. Select the flagged orchestrator to highlight its 16 sidebar chats, or choose **Created by** to go up one level.

[![A selected orchestrator in Code Stack with 16 connected sidebar chats and a list of their titles](docs/screenshots/map.png)](docs/screenshots/map.png)

| Projects | Threads | Flags |
| --- | --- | --- |
| [![Two expanded projects with Codex and Claude conversations](docs/screenshots/projects.png)](docs/screenshots/projects.png) | [![Recent conversations with unread dots, flags and activity indicators](docs/screenshots/threads.png)](docs/screenshots/threads.png) | [![Editing a flag with the comment “Track the release checklist”](docs/screenshots/flag.png)](docs/screenshots/flag.png) |

*The screenshots use fictional conversations. Select an image to see it at full size.*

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

The gate ad hoc signs the application and disk image for local use. Open the separate trial app at `src-tauri/target/release/bundle/macos/Code Stack.app` directly. On a removable disk, copy the app to a separate folder on your Mac’s internal drive first. Both builds use the name Code Stack. Keep the trial outside Applications to avoid replacing the installed copy. These paths assume the default Cargo target directory.

## Use Desk

Switch between **Desk**, **Projects**, **Threads** and **Map** in the sidebar. **Library** holds recently opened, pinned, archived and hidden items. Search across views and clear the query to return. Save a Desk view to keep its filters and selected tab.

**Recent** groups threads by project and nests recorded child conversations. Expand a group to see beyond its first five rows. **Waiting**, **Working**, **Unread**, **Flags** and **Watches** show matching threads individually, including folded children.

Counts cover up to 10,000 matching threads. Desk checks activity for the newest 48 per app, the selection and watches. The coverage line shows how many have activity or read status. **Waiting** requires an explicit signal. Working and unread counts can include estimates.

Use ↑ and ↓ to select a thread, ← and → to fold or expand children and Return to show details. Tab to **Open in Codex** or **Open in Claude** and press Return to open the thread. Escape returns from Handover to details, then closes details.

### Project notes and Knowledge Factory

For a thread with a project, **Project note** saves locally for the current profiles and exact project membership. If grouping changes, choose a copy of a previous note or start blank. A project discussion follows the ordinary Threads filters regardless of the selected Desk tab. It has its own review step before sending.

On macOS, choose **Connect** under **Knowledge Factory**. Focus the **Vault folder** field and enter the absolute path of the folder containing `Projects` and `Factory`, or drop that folder onto the field to fill it. Choose **Find hubs**, select a hub and click **Link hub** for this project group. **Manage** lets you unlink a project. Switching folders or disconnecting clears all hub links for the current profiles.

**Read summary** displays the hub’s reported update time when available. It shows **Where it stands** and **Current state** from the hub and the matching project section from **Waiting on you**. Vault access is on demand and read-only.

### Prepare a handover

Choose **Handover**, add a next step and record any checks. Optionally include related threads, a flag, the saved note or the linked hub summary. Choose **Review Markdown**, edit the text and use **Copy** to put it on the clipboard. This runs locally without sending a message. Closing details, switching threads or changing the profile, project membership or hub link clears the temporary draft.

## Find a conversation

The app keeps your filters and sort order and remembers your last Projects, Threads or Map layout for the current profiles. Search shows matching threads.

**Projects** groups conversations into expandable rows. **Threads** lists them across projects, with the project, app and latest update beside each title. Filtering to one app hides its repeated icon. Hover over a title for the full destination or choose **Thread details** from the row menu. Search results also show the branch when available. For tighter spacing, choose **Appearance → Compact rows**.

In **Threads**, a blue dot and heavier title mean unread. A hollow circle means seen. A dashed outline marks an estimate, and the space stays blank when read status is unavailable. Hover over a marker for details. A rotating ring means working, a clock means waiting, a square means stopped and a green check marks a confirmed finish for ten minutes. Narrow panes use icons alone.

### Follow conversations on the Map

**Map** groups conversations by project and color. Choose **Today**, **Yesterday**, **3 days**, **Week** or **Month**. These are local calendar days, and Month covers 30 days including today. The range replaces **Last activity**. Other filters still apply. Large maps show the 300 most recent conversations and indicate when more are available.

- **Connections.** Lines show recorded starts, forks and sidebar relationships. More connections make a circle larger. Connected conversations outside the range appear faded. Select a circle to see its connections and the **Open** button. Use the arrow keys, Home and End to move, Return to open and Escape to clear the selection.
- **Codex sidebar chats.** A number in an orchestrator counts its visible sidebar chats. Select the orchestrator to highlight them and browse the list, or choose **Created by** on a child to go back. A chat that coordinates others stays full-sized even when another conversation created it. Chats in a different project keep their project and filters. Code Stack checks the first turn and a matching completed creation event in local Codex history. Missing or ambiguous records leave the chat unlinked.
- **Claude side chats and scheduled tasks.** These follow their parent conversation and appear as small circles beside it. Runs of a scheduled task share one numbered circle. Select it or press Return to see the runs. When the parent is unavailable, runs and side chats appear as ordinary circles.

### Flag a conversation

Choose **Flag** in Desk details, or right-click a circle in **Map** or a row in **Threads** and choose **Add flag…**. Save with or without a comment. In Map or Threads, hover over the red flag to preview your comment, or click it to read, edit or remove it. You can also use the flag button in Map details or the **···** menu in Threads. For a scheduled task, choose an individual run. Flags stay on this computer with the current profiles across restarts and index rebuilds. Comments stay out of provider apps and agent chats.

### Watch activity

Hover or focus a circle to see its full title and activity. A dashed ring indicates work in progress. A check stays for ten minutes after a confirmed finish. The blue unread dot follows read status independently. A scheduled task shows activity for its latest listed run. Select **Watch** in Desk or Map details, including for an individual run. The Map keeps watched titles and states at the bottom across ranges and filters. Code Stack can notify you when a watched turn finishes while you’re in another view or app. Watches apply to this session, up to 24 conversations, and clear when you change profiles or clear the cache.

Activity uses local metadata. Codex reports lifecycle event types and may provide a scoped read receipt. Incomplete, compressed or stale records can leave status unavailable. Claude activity uses paired session markers. Code Stack must observe the completed-turn counter advance to confirm a finish. The last focus time can suggest an unread result, shown as **Possibly unread**. Hovering or focusing a circle leaves the provider’s read state untouched. While Code Stack is open in the background, a watched finish can trigger a generic notification on macOS or request attention on Windows. Select a watched title when its circle or scheduled task is visible to find it on the Map.

Each refresh records the local day of a conversation’s latest activity. A conversation continued today therefore stays in Yesterday if Code Stack indexed it yesterday. This history starts with 0.3.0. **Rebuild index** keeps it and **Clear cache** removes it.

### Browse and search

**Last activity** orders individual threads by their latest update. In **Projects**, it orders projects by their newest visible matching conversation, with empty projects last. Pins remain visible in Browse and can be selected using the Pinned filter.

Browse expandable projects or search by project, path, title, branch, alias or tag. Use the app filters and save a view to reuse its query and filters. Use the sidebar’s **Source status** panel to see indexed coverage or refresh.

| Action | Shortcut |
| --- | --- |
| Focus or select search | ⌘K |
| Refresh the index | ⌘R |
| Toggle Quick Launch while Code Stack has focus | ⌥Space |
| Move through conversations | ↑ or ↓ |
| Show Desk details or open a conversation in other views | Return |
| Back from Handover, close details, clear search or dismiss Quick Launch | Escape |

Closing the last window quits Code Stack. To open Quick Launch on its own, run the bundle executable with `--quick-launch`. Escape exits that standalone launch.

```sh
"./src-tauri/target/release/bundle/macos/Code Stack.app/Contents/MacOS/code-stack" --quick-launch
```

Native opening on macOS requires the `ChatGPT.app` or `Claude.app` bundle in Applications, with its expected bundle identifier and link scheme. It was tested with Codex **26.1218.51550** and Claude Desktop **19.39161.7**. Other versions open with an "untested" note. Code Stack rechecks the selected profile and conversation before asking macOS to open it. Native navigation can update recency in the original app. If opening fails, use **Copy title** to search in the original app. For an archived conversation, look in that app’s archive.

## Discuss with Codex or Opus

In **Map**, select a circle and choose **Start new chat**. For a scheduled task, choose **Chat** beside the specific run. Agent shows the selected thread and its provider. Type a question or select **How is this thread going?** to fill the draft. Nothing goes to a model until you send.

Each side question uses your matching CLI account to fork the thread’s latest saved context. Code Stack includes the current activity signal and up to six recent side exchanges. Work still in progress may not appear in the saved copy. If the selected session cannot be forked, Code Stack reports an error and leaves the draft in place. **Stop** cancels only the side request. Closing the panel hides the discussion. **End chat** discards it and restores your previous Agent chat and draft. Side chats stay out of Code Stack’s saved history. Provider retention policies and quota still apply.

Chat requires at least one verified desktop profile for scoped history. Sign in to the selected provider’s local CLI with your subscription account. Use the same account as in the desktop app. Code Stack checks CLI sign-in separately and cannot verify that the accounts match. If prompted, copy the sign-in command into your terminal, then return and recheck. Sending requires a ready provider.

Open the chat panel beside search, choose **Codex** or **Opus**, and start a thread or reopen one from history. **Send** or Enter shares your draft and recent thread messages with the selected provider, which may process them remotely and consume subscription quota. Shift+Enter adds a line. To resize the docked panel by keyboard, focus its divider and press the left or right arrow.

For Codex, **CLI default** leaves model choice to the local CLI and is available when the cache has no usable list. Once Codex is ready, **Refresh models** rereads `~/.codex/models_cache.json` and shows validated IDs for models with `list` visibility. If a saved model becomes unavailable, refresh the list and choose an available model or **CLI default** before sending. Code Stack saves the choice for the current combination of verified profiles. Claude uses the fixed **Opus (latest)** alias.

For an overview, enable **Workspace** or choose the recent-projects suggestion. Both prepare an attachment for inspection before you send. It contains only project display names, conversation counts and activity dates for active, visible indexed projects in the current scope. Code Stack redacts verbatim echoes of the full attachment. A reply can still mention individual details, which are saved with the thread and can reach another provider if you switch and send again.

Use **Stop** to cancel a pending reply and history to archive or restore chats. Code Stack requests a restricted discussion mode from the CLI. Managed CLI policies, including administrator-configured hooks, still apply, as do the provider’s data retention policies.

## Local data

Code Stack reads provider metadata for verified local profiles and writes only to its own app data. It uses Codex’s conversation name for titles and shows an untitled label if the name is empty. Older Codex conversations without verified ownership are excluded. Saved views, pins, flags, aliases, tags and project links are scoped to the currently verified combination of profiles.

On macOS, automatic scans skip project-folder and Codex conversation-file checks under `/Volumes`, including paths that reach it through symlinks. **Source status** counts skipped Codex conversation-file checks. If automatic grouping lacks a verified project folder on an external volume, use **Link projects…** from the project menu. Explicitly opening a conversation on an external drive can still show a macOS permission dialog. Existing macOS permissions apply.

On macOS, the trial uses `~/Library/Application Support/local.codestack.desk/` for `metadata-v1.sqlite`, `preferences-v1.sqlite` and the separate `chats-v1.sqlite` for Code Stack chat history. It starts fresh without migration. The older app keeps its settings and history under `local.codestack.dashboard`. Chat history stores successful user and assistant messages, including which provider answered. An attachment marker records when workspace context was sent. The attached summary itself is discarded. Index maintenance leaves settings and chat history intact.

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
- [Desk](Plans/009-desk.md)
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
