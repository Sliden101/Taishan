# Coding standards

## Test seams

Test behavior at the seam a production caller uses. A good test survives internal refactors; if it
must change when a private field is renamed, it is testing past the interface.

- Prefer the module interface that owns the rule. If the rule has no interface, fix the design before
  adding a test hook.
- Use the Runtime seam for interaction order, rendering, persistence, and cross-screen behavior.
- Do not read or write private fields, cells, maps, or widget internals from tests. Needing private
  state means the seam is wrong.
- Do not assert exact widget trees, private helper output, storage filenames, or parser internals.
- No production `#[cfg(test)]` accessors, test-only flags, or parallel test implementations. Use a
  scripted adapter or fixture at an existing seam.
- Prefer real app state, a temp data directory, file-backed manifests, and fixture plugins over mock
  success paths.
- Assert outcomes: what is visible, what can be pressed, what persists, what request occurs, and
  what content is returned. Avoid tautologies and assertions that only echo the mock.
- Test one behavior at a time, including the boundary or transition that can plausibly regress. Do
  not pin incidental defaults or copy the implementation into the assertion.
