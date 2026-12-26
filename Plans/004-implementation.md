# Implementation and testing

The dashboard offers Projects, Threads, search and Quick Launch. The list layout
belongs to the selected profile combination. Sorting projects by last activity
uses the newest visible matching conversation in each project. The flat view
sorts individual conversations across projects before pagination.

## Automated coverage

Run the [gate](../README.md#verification) for the repository and application.
Frontend tests use synthetic conversations. Rust tests exercise scoped metadata
and preferences, read-only adapters, chat storage, fake CLI processes and
[activity tracking](006-map-view.md). The release gate also exercises search
against a synthetic 10,000-thread index.

## Platform coverage

The macOS release workflow builds an app and a disk image for local use.
Check a clean install, an empty index, cached startup and complete exit
separately. Exercise keyboard navigation in WKWebView and check scroll
restoration after returning from the provider app. See the
[native verification matrix](003-phase-1-compatibility.md) for open cases.

Windows discovery, installer, WebView2 behavior and provider integration need
independent verification on Windows.
