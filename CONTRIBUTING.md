# Contributing to DcVectorDB

Thanks for taking the time to contribute. Issues and pull requests are welcome
in **Chinese or English** — use whichever you are comfortable with.

By participating you agree that your contributions are licensed under the
[MIT License](LICENSE).

---

## Ways to contribute

| Type | Notes |
|---|---|
| **Bug report** | Include the backend + version (Qdrant 1.7, Milvus 2.4, …), the exact error text, and steps to reproduce. |
| **Feature request** | Describe the workflow you are trying to complete, not just the widget you want. |
| **New adapter** | The highest-value contribution — see below. |
| **Docs / translation** | README fixes, or a new UI language in `src/i18n.tsx`. |
| **UI polish** | Layout, accessibility, dark-theme contrast. |

## Development setup

```bash
npm install
npm run tauri dev      # frontend hot reload + Rust incremental build
```

Requirements: **Node.js 18+** (Node 16 fails — Vite 5 needs the global
`crypto`), **Rust 1.89+**, and the Tauri v2 system prerequisites.

Before opening a pull request, make sure both halves still compile:

```bash
npx tsc --noEmit                    # frontend type check
cd src-tauri && cargo check         # backend
```

## Project conventions

- **No hardcoded UI strings.** Every label goes through `t("some.key")`, and the
  key must be added to **both** the `en` and `zh` dictionaries in
  `src/i18n.tsx`. Missing keys fall back to the key name and look broken.
- **One wrapper per command.** Frontend calls live in `src/api.ts`; do not call
  `invoke()` directly from a page.
- **Argument naming.** Tauri converts Rust `snake_case` parameters to
  `camelCase` on the JS side. A Rust `connection_id` must be sent as
  `connectionId`, otherwise the command fails with
  `missing required key connectionId`.
- **Unsupported operations return an error, never panic.** Use
  `AdapterError::Unsupported("op_name")` and declare the matching flag in
  `capabilities.rs`.
- **Rust**: run `cargo fmt` before committing. Keep adapters free of
  cross-adapter dependencies.
- **Commits**: [Conventional Commits](https://www.conventionalcommits.org/)
  (`feat:`, `fix:`, `docs:`, `chore:`, `refactor:`). Scope optional, e.g.
  `fix(qdrant): strip /v1 prefix`.

## Adding a new adapter

1. Create `src-tauri/src/adapters/<name>.rs` and implement `VectorAdapter`.
   Every method has a default stub returning `Unsupported`, so only implement
   what your backend really supports.
2. Declare its capabilities in `capabilities()` — the UI uses these flags to
   show or hide controls.
3. Register the factory in `AdapterRegistry::default()`
   (`src-tauri/src/adapters/mod.rs`).
4. Add the display name and URI placeholder in `src/App.tsx` /
   `src/pages/Connections.tsx` so the form guides the user.
5. Verify against a real instance: health check, `list_collections`,
   `list_vectors` pagination, and one `search` call.

Please state in the PR which backend version you tested against.

## Pull request checklist

- [ ] `npx tsc --noEmit` passes
- [ ] `cargo check` passes (and `cargo fmt` applied)
- [ ] New UI strings added to both `en` and `zh` dictionaries
- [ ] Tested against a real backend instance (say which version)
- [ ] No build artifacts committed (`target/`, `dist/`, `node_modules/`, `*.exe`)

## Reporting a good bug

A useful report contains:

1. Backend type and version
2. What you did, step by step
3. What you expected
4. What happened instead — the exact error message shown in the UI
5. OS and app version

If the problem involves a specific collection, mention its dimension and
distance metric. Dimension mismatches between the embedding model and the
collection are the single most common cause of failed searches.

## Be respectful

Keep discussions technical and kind. Harassment or personal attacks are not
tolerated.
