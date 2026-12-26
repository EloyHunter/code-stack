# Architecture and data boundaries

Code Stack helps you return to a specific conversation. A project can have
several working directories and two providers can show the same title.
Use the provider, verified profile and native conversation identifier to
resolve the destination. Never fall back to the most recent thread.

## Data flow

1. Read the [provider adapters](../src-tauri/src/providers.rs) for how the app
   discovers local profiles and checks ownership. Keep provider stores read-only.
2. Index conversation metadata in the local SQLite cache. Keep saved views,
   tags and project links scoped to the selected combination of profiles.
3. Show matching projects or threads in the dashboard. Search and Quick Launch
   use the same index. The [Map](006-map-view.md) adds time ranges and connections.
4. Recheck the target before [opening it](003-phase-1-compatibility.md).
   If a target is unavailable, explain the failure and offer a manual search.
5. Keep [agent chat](005-agent-chat.md) separate from indexing. Show the user
   what a workspace attachment includes before they send it.

## Verification

Use synthetic fixtures for indexing, profile isolation, duplicate titles,
worktrees and malformed metadata. Test native opening separately on each
supported platform. Keep provider exports and machine-specific records out of
the repository. See the [verification steps](../README.md#verification).
