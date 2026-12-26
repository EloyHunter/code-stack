# Code Stack · Design spike 002

Interactive offline mockups for the [dashboard](001-implementation-plan.md)

Make the project tree the home view. As soon as someone types, show one ranked list of threads across the selected projects. Clearing the query brings back the tree. Quick Launch gives people who already know a few words a shorter path to the same results.

[Compare all four screens](../Mocks/Previews/Code-Stack.png)

| Open an interactive mock | What to try | Screen captures |
| --- | --- | --- |
| [Browse](../Mocks/01-browse.html) | Expand Orbit, show all threads, pin another project and switch between apps. Use Appearance to try compact rows and dark mode. | [Desktop](../Mocks/Previews/01-browse.png) · [Narrow](../Mocks/Previews/01-browse-narrow.png) · [Compact dark](../Mocks/Previews/04-compact-dark.png) |
| [Search](../Mocks/02-search.html) | Look for “Review the release checklist” in Fieldnotes. Orbit has the same title. Try `release/automation` for a branch-only match. Switch to Codex, then clear the filters. | [Desktop](../Mocks/Previews/02-search.png) · [Narrow](../Mocks/Previews/02-search-narrow.png) |
| [Quick Launch](../Mocks/03-quick-launch.html) | Press ↓ twice and Return to preview the Fieldnotes destination. Escape returns to Browse. Use ⌥ Space inside the page to see recent threads. | [Desktop](../Mocks/Previews/03-quick-launch.png) · [Narrow](../Mocks/Previews/03-quick-launch-narrow.png) |

All three files contain the same prototype at different starting points. Each works on its own with fictional data. The preview shows where a click would go. It never opens a real conversation. Custom views, pins and appearance changes last until the page reloads.

## Interaction checks

Expand two projects and check how many conversations fit. Try the same search
with an app filter and with a branch name. Use the keyboard to choose between
duplicate titles, then clear search and check that the project list returns.

These prototypes illustrate early navigation ideas. The current app also
includes a flat thread list, [Map](006-map-view.md) and [agent chat](005-agent-chat.md).
Native navigation and activity tracking require separate checks in the app.
