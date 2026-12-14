# Language

English for all project-owned identifiers, comments, UI text, logs, tests, docs and scripts. Conversation may use the user's language.

# Formatting

2 spaces, LF, final newline (EditorConfig and `rustfmt.toml` match). Run `cargo fmt --all` after Rust changes. In Rust, one blank line after imports and between items.

# Code comments

Write an English explanation immediately above every new Rust item, including traits, trait methods, implementations, functions, types and constants. Use doc comments for documented items and regular comments for implementation blocks. Add comments above new or changed logic blocks to explain their purpose and the reasoning behind state, event handling and other decisions. Update existing comments when behavior changes.

# Layout

The product's name is written in `product.toml` only; code, scripts and workflows read it from there (`ws-product` in Rust, `scripts/lib/product.sh` in shell). Never write the product name in code, identifiers, file names or tests: crates and types are named without it. The one exception is the folder of the executable, `apps/mdesk-desktop`.

One language per file: never write shell, AppleScript or any other language inside a Rust string.

Workspace: `apps/*` (executables), `crates/*` (libraries). Dependencies: `apps/mdesk-desktop` → `app` → `ui` → `link`, `capture`, `updater`; `capture` → `link`. Keep the executable a thin entry point. `link`, `capture` and `updater` never depend on the interface. No `unsafe` (`unsafe_code = "deny"`). Update `docs/` when the architecture or the wire protocol changes.

# Interface

Use GPUI Kit (`gpui-kit`) and its default icons. Reference: <https://gpui-kit.com/llms-full.txt> ("Coding Guides"); it wins over this file for GPUI Kit usage.

- Kit components over hand-built elements; size tokens, not inline `px(...)`; colors from `cx.theme()`.
- Stable ids from identity, never list indexes.
- Keep tasks and subscriptions on their owner. Retained UI text is `SharedString`.
- No state changes or focus requests in `render`.
- Show actionable failures in the UI, not only logs.
- Default to headless verification. Only build an app bundle, launch the app, or inspect its UI when the user explicitly requests it.

# Security and privacy

- Nothing of the screen is captured or sent before the person at this Mac has allowed that viewer.
- Everything after the handshake is encrypted. Treat every byte from the network as untrusted and bound its size.
- Do not commit screenshots or logs that show a person's name, machine name, home path or screen contents.

# Tests

Rust tests live in the owning package's `tests/` with descriptive names. No inline test modules in production files.

# Checks

Run `bun run check` before finishing. Commit or push only when the user asks.
