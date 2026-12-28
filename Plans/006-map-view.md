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
- A numbered orchestrator shows how many Codex sidebar chats are visible.
  Select it to highlight the group. Select a child and choose **Created by**
  to return to its parent.

[Activity tracking](../src-tauri/src/activity.rs) uses local signals. Codex
can supply lifecycle events and a scoped read receipt. For Claude, the app
needs to observe a completed-turn counter advance. The last focus time gives
an estimate of read status. An update time alone cannot establish completion.

## Sidebar chats and flags

The [Codex adapter](../src-tauri/src/providers/codex_sidebar.rs) checks
agent-created conversations in the verified profile. A link requires a
unique owner of the first root turn and a one-to-one time match with a
completed thread creation. Chats that share a root can link to the direct
creator in an earlier chat's first turn. Each step back to the root owner
needs its own one-to-one match, and later turns can only veto it. Explicit
spawn links take priority. Missing or ambiguous evidence leaves a
conversation unlinked. Indexing requires no model call.

The Map shows counts from one. Before selection it lists sidebar chats by
title and project, newest first. Chats outside the chosen range follow the
others and are labelled.

**Start new chat** opens a separate discussion about a specific conversation.
Sending a question requests a fork from its provider. Code Stack checks that
the provider returned a different session ID. Ending the discussion clears
the side exchanges and restores the previous Agent draft.

Flags follow a conversation across Projects, Threads and Map. The local
preferences database stores each comment under a profile and thread key.
An empty comment keeps the flag. Removing the flag deletes its row.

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

For 0.3.7, synthetic fixtures covered a creator, an orchestrator and sixteen
sidebar chats, including return navigation, flags and keyboard focus.
Chromium and a macOS WKWebView displayed the group at desktop and narrow
widths. The [README screenshots](../README.md) use fictional data.
