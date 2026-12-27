# Pending work

What's left from the full code review of 2026-11-06. Finished items are removed, so the numbers have gaps.

**Most of this comes from reading the code, not from a failing test or a measurement**, so the real impact isn't
confirmed. Reproduce each problem before changing it, and turn the reproduction into a regression test.

## Before the next release

- [ ] Work through `FEATURE_REVIEW_CHECKLIST.md`. Its (UI) items were done in Edge on 2026-12-27 (four fixes, #164 to
      #167); what is left needs a real library, real drives and shares, or a decision.
- [ ] Decide whether to commit the checklist. (Release notes go under `## Unreleased` in `CHANGELOG.md`.)
- [ ] Quit the desktop app after an edit and check the sidecar was written, and try a real update. The server side of
      quitting is checked (a real server, an edit, stdin closed: the sidecar is written); the app itself isn't.

## Speed and memory

Measured as fine, so not worth changing: `prepare_cached` (saves 2 µs a statement), session checks (0.3 ms), row and grid queries (2–3 ms), SQLite memory at
100,000 models (about 130 MB peak).

## Code structure

