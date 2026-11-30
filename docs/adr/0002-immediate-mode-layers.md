# Immediate-mode view, screen actions, and one effect bus

Taishan uses Rune's immediate-mode loop: a single mutable `State`, a `view(&State)` that rebuilds
the element tree, handlers queued between frames, and `Latest<T>` for off-thread work. That is
already the useful part of MVC: the domain modules are the model, screens are the view, and
`State` methods plus widget handlers act as controllers. Literal MVC would add long-lived
controller objects and model-change observers that Rune already replaces with a full rerender.

We chose to keep the runtime and deepen the seams instead:

- Domain rules stay in the owner modules from ADR-0001 (`reading`, `shelf`, `source_catalog`,
  `source_session`, `reader`, `covers`, `store`).
- Screen modules render and emit actions. They must not persist profiles, mutate domain state, or
  perform navigation side effects while building elements.
- Per-screen action functions own persistence, navigation, and domain calls. A view refactor must
  not silently change what is saved.
- Effects land on one effect bus (`EffectEvent`, drained by `poll`) instead of ad-hoc `Latest`
  fields and pending flags.
- Ports are added only where a test needs to replace a real boundary (auth, source content, cover
  transport); concrete `cfg` adapters stay the default elsewhere.

Consequences:

- No controller structs, observer graph, or Redux-style immutable store. `State` stays the single
  mutable owner, and `view` stays a function of it.
- The migration is incremental: the auth effect boundary landed with the sign-in repair; navigation,
  screen actions, and the effect bus follow as separate slices. Each slice keeps the app shippable
  and the existing Runtime tests as the behavioral check.
- New screens must add an action path and a chrome entry, not another match arm in `lib.rs`.
