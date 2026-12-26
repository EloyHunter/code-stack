# Agent chat

## Design

A resizable panel beside search hosts discussions with Codex or Opus. Each thread has a selected provider, persistent history and reversible archive state. On a narrow window the panel overlays the dashboard. Visibility and width belong to the current profile combination. Browse continues to order project headers by the newest visible matching conversation across pinned and unpinned projects.

Only an explicit send invokes a model. The selected provider receives the draft and bounded recent messages from that Code Stack thread. Switching providers shows the new destination before sending. For a workspace overview, the user can attach and inspect a bounded summary of active, visible indexed projects across the scope, independent of Browse filters. The recent-projects suggestion also prepares this attachment for inspection. Include only project display names, conversation counts and activity dates. Exclude archived conversations and hidden projects.

Store chat messages in a separate guarded, app-local SQLite database scoped to the verified profile combination. Require at least one verified desktop profile for scoped history. Commit each successful exchange together. Store a marker when context was attached and discard the attachment after the request. Redact verbatim full-attachment echoes. Other project details in replies persist and may be sent with recent history after a provider switch. On scope changes, clear the previous view, cancel pending work and ignore stale replies.

Run one request at a time using the chosen local CLI, a neutral working directory, restricted environment and fixed discussion-only arguments. Pass prompts on standard input. Request restricted discussion modes and ephemeral sessions. Managed CLI policies, including hooks, still apply. Require ready subscription sign-in before sending and show terminal sign-in instructions when needed. CLI authentication does not verify that the accounts match. The provider can process requests remotely, use quota and apply its retention policies. Bound prompt size, output and runtime. Stop and app exit terminate the active process. Only final assistant text belongs in the chat.

## Targeted verification

Use disposable databases, synthetic provider inventory and fake CLI processes. Keep the original mockups as references.

- Compare Browse default and explicit activity orders with native and local pins, archived or filtered-out activity, empty projects and collapsed headers. Check name ordering and Pinned filtering separately.
- Exercise creation, resuming, switching provider, archive and restore, profile isolation and persistence. Inject cancellation and process failures. Check that the composer retains the draft and the database contains only complete exchanges.
- Capture fake CLI arguments, working directory, environment and stdin. Check history and attachment size bounds, one-turn context, blocked sends for all non-ready CLI states, malformed or excessive output, safe error messages, timeout and process cleanup.
- Check panel toggle and resize with pointer and keyboard, narrow-window layout, dark appearance, dashboard shortcuts and safe rendering of provider text. Test pending dismissal and reopening, preventing duplicate sends, and a scope switch with an outstanding reply.
- Compare the context preview and outgoing request with filtered dashboard data. Include a visible project outside the current filter and exclude hidden, archived and path or ID fields. Verify that opening, retrying status, typing, selecting the recent-projects suggestion and switching providers never start a model turn.

Windows native opening and agent execution require separate platform verification. These checks use synthetic inputs and do not establish real provider availability or account status.

## Model selection and macOS scans

The Model picker offers **CLI default** for Codex and validates IDs with `list` visibility from `~/.codex/models_cache.json` when the local Codex CLI is ready. **Refresh models** rechecks readiness and rereads the cache. Code Stack stores the selection with the current combination of verified profiles and validates an explicit selection again before sending. A stale selection requires choosing an available model or **CLI default**. Claude uses the fixed **Opus (latest)** alias. Sending still requires a ready local CLI sign-in.

On macOS, automatic scans skip project-root and Codex conversation-file checks through `/Volumes` and its system data path, including symlink targets. Source status counts skipped Codex file checks. External projects without a verified root may need explicit linking. Opening a conversation explicitly can still trigger a macOS permission dialog. Existing macOS permissions apply.
