# Project notes and scoped chat

Choose the note icon next to a project in Map or Threads. Type in the right
panel to save a note locally, even while offline. The note belongs to the
project and the current combination of verified profiles. It survives a
restart or index rebuild. If grouping changes leave more than one possible
owner, choose a copy or start blank. The originals stay available.

## Review a question

The panel uses the current date range and filters. Map starts Today at local
midnight. Threads uses a rolling day. **Thread details** shows the matching
conversations and summary coverage. The preview includes the saved note,
matching thread metadata and relationships within the selection, even when
the list or Map displays only part of the result.

To add evidence, select a match, paste an excerpt and choose **Extract
locally**. Review the selected sentences and choose **Include summary**.
You can remove a summary before sending. The extractor uses English keywords
to select up to two sentences. It accepts up to 12,000 UTF-8 bytes per excerpt
and returns up to 600 bytes. These verbatim sentences may contain sensitive
information or omit context. The feature does not fetch provider transcripts.

Choose a provider, type a question and open **Review exact request**. Check
the instructions, note, thread details, included summaries, recent exchanges
and question. Confirm the preview and choose **Send**. Changes require another
review. One send uses the selected provider's CLI account and quota. The
provider's retention rules apply. Opening the panel, saving a note and
extracting a summary require no model calls.

Context is limited to 24,000 UTF-8 bytes, prior discussion to six exchanges
and 32,000 bytes, and the question to 16,000 bytes. If a limit is reached,
narrow the filters, shorten the text, remove summaries or clear the discussion.

## Review a proposed edit

Compare the original note and proposed replacement. **Apply** replaces the
entire note. **Discard** leaves it unchanged. **Undo** restores the previous
version once. A revision check protects newer edits from both Apply and Undo.
The project discussion, summaries and Undo are temporary. Closing the panel
or changing scope ends the discussion.

## Verification

Synthetic data and fake providers covered persistence, duplicate project names,
grouping changes, failed saves, scope changes, review, cancellation and edits
during a pending request. A case with 411 matches included 105 grouped runs
exactly once. A macOS WKWebView with simulated commands covered both entry
points, keyboard focus, narrow layouts and edit recovery. Native application
integration, live providers and Windows WebView2 remain unverified for this
feature. The CLI discussion adapter is unavailable on Windows.
