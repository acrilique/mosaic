# Instructions for agents

- Comments and commit descriptions should never paraphrase the code. Instead they should (only if necessary) explain the reason why the change was done.
- Always work in feature branches instead of directly on the main branch.
- The app's shortcuts are bound on the root element, above everything that can have the focus, and a widget with keys of its own passes on the ones it has no use for: a field passes on Enter, Escape and the arrows at the ends of its text, an open menu the left and right arrows. A shortcut on a key that means something inside such a widget is bound with `PLAIN` (`crates/app/src/ui/mod.rs`), not `"Mosaic"`, and a new kind of widget that takes keys is added to `PLAIN`.
- A test that presses a key inside a field or a menu also asserts that the app did nothing else with it: the viewer as it was, the same photo, no dialog.
