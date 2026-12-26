# Map activity and watching

Each circle represents a conversation with activity in the chosen period.
The Map groups circles by project and draws a connection only when the provider
records a relationship. The [Map controls](../README.md#find-a-conversation)
cover keyboard access, date ranges and filtering.

## Reading the Map

- A dashed outline indicates work in progress. It stays still with reduced motion.
- A check lasts ten minutes after a confirmed finish. The unread dot follows
  read status independently. Hover or focus reveals the title and activity
  without opening the conversation.
- A scheduled task groups its runs and reflects the latest listed run. Open
  its details to choose an individual run to watch.

[Activity tracking](../src-tauri/src/activity.rs) uses local signals. Codex
can supply lifecycle events and a scoped read receipt. For Claude, the app
needs to observe a completed-turn counter advance. The last focus time gives
an estimate of read status. An update time alone cannot establish completion.

## Watches

Choose **Watch** to keep a conversation in the strip below the Map across
range and filter changes. The strip supports up to 24 conversations per app
session. Clearing the cache or changing profiles clears the list. A temporary
loss of a provider hides titles while the app waits for the same profiles.

## Verification

[Frontend tests](../tests/map.test.mjs) use synthetic data. Check reduced motion,
keyboard focus, overlapping circles, narrow layouts and a change of profiles.
Native notification delivery, VoiceOver, end-to-end provider transitions and
Windows behavior still require separate checks.
