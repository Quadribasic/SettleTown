# SettleTown Development Guide

## Commit Message Conventions

SettleTown uses [Gitmoji](https://gitmoji.dev/) shortcodes at the start of commit messages, and most commits should include a reference to the corresponding Linear ticket on the last line (e.g., `Fixes ST-XXX` or `Refs ST-XXX`):

```text
<gitmoji> <Commit message summary>

Refs ST-XXX
```

### Project-Specific Gitmoji Conventions

| Shortcode | Emoji | Usage |
| --- | --- | --- |
| `:package:` | 📦 | **Entity work** (entity schemas, definitions, loaders, spawners, and entity-related tooling) |
| `:sparkles:` | ✨ | New features |
| `:art:` | 🎨 | Sprites, artwork, and visual assets |
| `:recycle:` | ♻️ | Refactoring and code reorganization |
| `:book:` / `:pencil2:` | 📖 / ✏️ | Design documents and documentation |
| `:speaker:` | 🔊 | Audio and sound effects |
| `:bug:` | 🐛 | Bug fixes |
| `:robot:` | 🤖 | Agentic development (`AGENTS.md`, agent rules, and AI-assisted workflow updates) |

### Example

```text
:package: Add entity JSON schema and clean up legacy sprite assets

Fixes ST-42
```

## Testing & Code Coverage

Run the test suite with:

```sh
cargo test
```

If [`cargo-llvm-cov`](https://github.com/taiki-e/cargo-llvm-cov) is installed (`cargo install cargo-llvm-cov`), you can measure test coverage locally:

- **Terminal summary:**

  ```sh
  cargo llvm-cov --summary-only
  ```

- **HTML report:**

  ```sh
  cargo llvm-cov --html --open
  ```
