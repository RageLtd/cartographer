# Cartographer

Codebase structure mapping MCP server — because your agent shouldn't have to re-read every file.

## Overview

Cartographer is an MCP server that builds and maintains an import graph of your codebase using Tree-sitter AST parsing. It stores file metadata and import edges in a SQLite file on your machine, then answers graph queries with a bounded breadth-first walk over the edges. It needs no database server. Started with `--parse-only` it is a pure parser, and something else — such as mimir — owns the graph.

Designed to complement [Goldfish](https://github.com/RageLtd/Goldfish) — Goldfish remembers what you *did*, Cartographer maps what *exists*.

```
File path → Tree-sitter AST parse → Store imports/symbols in the SQLite file
                                              │
Agent writes/edits → compare content hashes → Re-parse changed files, drop deleted ones
                                              │
Agent queries → Walk import graph (BFS, bounded) → Return relevant files
```

## Install

Add the marketplace and install:

```
/plugin marketplace add RageLtd/claude-plugins
/plugin install cartographer@rageltd
```

That is all there is to install. Nothing else has to be installed or running: there is no database server, and the index is a file Cartographer creates for itself.

What the plugin sets up:

- **The MCP server.** The plugin's manifest (`.claude-plugin/plugin.json`) registers it, so the `cartographer_*` tools appear in every session with nothing added by hand.
- **The binary.** On the first session the plugin downloads the build for your machine from the latest [GitHub release](https://github.com/RageLtd/cartographer/releases) into `~/.cartographer/bin`, and checks for a newer one at the start of each later session. This needs `curl` and a connection to GitHub. If a download fails, the binary already installed is kept and the failure is reported.
- **Hooks, slash commands and skills**, listed below.

Then index a project once, with `/cartographer:index`.

Supported: macOS on Apple silicon and Intel, and Linux on x64. Windows is not supported.

## Languages

Built in (compiled into the binary, hand-written extractors):

- TypeScript / JavaScript / TSX / JSX (via `tree-sitter-typescript`, `tree-sitter-javascript`)
- Rust (via `tree-sitter-rust`)
- Ruby (via `tree-sitter-ruby`)
- Elixir (via `tree-sitter-elixir`)

Only imports of local code become edges; installed packages, external crates and gems do not.

In a JavaScript or TypeScript monorepo, local code includes the other packages of the workspace. An import such as `@scope/core/util` is followed to the file inside that package when:

- a `package.json` above the importing file has `workspaces`, as a list or as an object with a `packages` list, and one of its patterns names the package's directory. A pattern segment may hold one `*`; `**` and `!` exclusions are not understood, and neither is `pnpm-workspace.yaml`.
- the package exposes that subpath. With an `exports` map, only the subpaths it lists resolve: exact keys, and patterns with one `*`. Where an entry gives conditions, the first one, in the order written, whose file exists is used. Without `exports`, the bare name resolves through `module`, then `main`, then an index file, and a subpath is a path inside the package.

`tsconfig.json` path aliases are not followed.

### Language pack

Files in other programming languages are parsed with grammars from the [tree-sitter language pack](https://github.com/xberg-io/tree-sitter-language-pack), with nothing to install. Python, Go, Java, C, C++, C#, Kotlin, Swift, PHP, Lua and Scala are among them. A pack language is used when the pack has a tags query for it and it is a programming language; data and markup formats such as JSON and Markdown are not indexed.

- The first file in a pack language makes Cartographer download the pack's parser bundle for the platform (about 28 MB) from the pack's GitHub release. It is kept under `~/.cartographer/tree-sitter-language-pack/` and no later run downloads it again. Without a network connection, files in that language fail to parse with the download error and the rest of the project is indexed.
- The pack has no bundle for macOS on Intel, so pack languages are unavailable there.
- Symbols come from the pack's tags query. Import edges exist for Python (`import` and `from … import` of modules in the project) and for C and C++ (`#include "…"`, not `#include <…>`). Files in the other pack languages can be searched by symbol and have no edges in the graph.
- A built-in language or a host grammar that owns an extension is used in place of the pack.

### Host grammars

A grammar the pack does not have, or one you want your own queries for, can be added without rebuilding Cartographer. A grammar is a directory under `~/.cartographer/grammars/<name>/` (set `CARTOGRAPHER_HOME` to move the data dir):

| File | Purpose |
|------|---------|
| `<name>.so` (or `.dylib`) | Shared library from `tree-sitter build`. Must target tree-sitter ABI 13–15; the current CLI emits 15. |
| `language.json` | Manifest: `extensions` (required), `resolvers`, and optional `name`, `library`, `symbol`, `tags`, `imports`, `default_visibility`. |
| `tags.scm` | Symbols, using tree-sitter's [code-navigation convention](https://tree-sitter.github.io/tree-sitter/4-code-navigation.html): `@definition.<kind>` on the defining node, `@name` inside it, optional `@doc` (with `#strip!` / `#select-adjacent!`). Most official grammars ship one under `queries/`. Cartographer adds an optional `@visibility` capture for the node that marks a definition public. |
| `imports.scm` | Imports, Cartographer's own convention: `@import.specifier` on the module/path node, `@import.symbol` on each imported name. |

Grammars are loaded **only** from this directory — never from the project being indexed — because loading a shared library runs arbitrary code. Run `cartographer grammars` to list what loaded and see why anything didn't.

Example, Python:

```bash
git clone https://github.com/tree-sitter/tree-sitter-python
mkdir -p ~/.cartographer/grammars/python
tree-sitter build -o ~/.cartographer/grammars/python/python.so tree-sitter-python
cp tree-sitter-python/queries/tags.scm ~/.cartographer/grammars/python/
```

`~/.cartographer/grammars/python/imports.scm`:

```scheme
(import_statement name: (dotted_name) @import.specifier)
(import_statement name: (aliased_import name: (dotted_name) @import.specifier))
(import_from_statement
  module_name: (dotted_name) @import.specifier
  name: (dotted_name) @import.symbol)
```

`~/.cartographer/grammars/python/language.json`:

```json
{
  "extensions": [".py"],
  "default_visibility": "public",
  "resolvers": [
    { "module-path": {
        "separator": ".",
        "extensions": [".py"],
        "index_names": ["__init__"],
        "root_marker": "pyproject.toml",
        "source_dirs": ["", "src"]
    } }
  ]
}
```

Two resolver strategies exist, tried in order. `relative-path` handles `./foo`-style specifiers against the importing file's directory (`extensions`, `index_names`). `module-path` splits on `separator`, walks from the nearest ancestor containing `root_marker` (or each ancestor of the file when unset) through `source_dirs`, and treats a trailing segment that isn't a module as an imported item (`extensions`, `index_names`, `strip_prefixes`). Relative dotted imports like Python's `from .sibling import x` are not resolved yet.

A host grammar may claim an extension a builtin owns; the manifest's registration wins and `cartographer grammars` shows the builtin as overridden.

Adding a *built-in* language still means a grammar crate dependency, a `BuiltinLanguage` variant in `src/parser/registry.rs`, and an extractor in `src/parser/`.

## MCP Tools

| Tool | Purpose |
|------|---------|
| `cartographer_index_project` | Full index of all supported files in a project |
| `cartographer_query` | Walk the import graph from entry points, return relevant files |
| `cartographer_search` | Full-text search across file paths and symbol names |
| `cartographer_get_file_info` | Detailed file info: symbols, imports, dependents |
| `cartographer_find_cycles` | List each group of files that depend on one another in a cycle |
| `cartographer_find_uses` | Find every use of a symbol across the project, by file and line (TypeScript and JavaScript) |
| `cartographer_uses_in_file` | Find where one file uses a symbol another file exports; needs no index |
| `cartographer_parse_file` | Parse a single file's AST and store in DB |
| `cartographer_detect_changes` | Re-parse new and changed files, remove deleted ones, and list both |
| `cartographer_stats` | File count, import edges, languages breakdown |

### Resources

| Resource | Description |
|----------|-------------|
| `cartographer://project` | List all indexed projects and file counts |

## Slash Commands

| Command | Purpose |
|---------|---------|
| `/cartographer:index` | Index the current project |
| `/cartographer:deps <file>` | Show what a file depends on |
| `/cartographer:impact <file>` | Blast radius analysis — what breaks if you change a file |
| `/cartographer:search <query>` | Search files and symbols |
| `/cartographer:cycles` | Find circular dependencies |
| `/cartographer:stats` | Show index statistics |
| `/cartographer:info <file>` | Detailed file info (symbols, imports, dependents) |

## Hooks

Cartographer hooks into Claude Code sessions to provide structural context automatically:

| Event | What it does |
|-------|-------------|
| **SessionStart** | Downloads/updates the binary, injects graph-first guidance and index status |
| **UserPromptSubmit** | Extracts file mentions from prompts, injects their graph neighborhood |
| **PreToolUse (Read)** | Injects imports/dependents context when Claude reads a file |
| **PreToolUse (Edit/Write)** | Injects blast radius before Claude modifies a file |
| **PostToolUse (Edit/Write/Bash)** | Tracks changed files via `git diff`, reports lines changed + dependents |
| **PostCompact** | Re-injects structural summary of modified files after context compaction |

## CLI

The binary doubles as both an MCP server and a CLI for hooks:

```bash
cartographer                # Start MCP server (stdio transport, index in ~/.cartographer)
cartographer --parse-only    # Start MCP server without opening the index (parsing tools only)
cartographer grammars        # List built-in + host grammars; exit 1 if a host grammar fails to load
cartographer parse <file>    # Parse one file with every loaded grammar; print imports + symbols as JSON
cartographer hook:context    # SessionStart hook
cartographer hook:prompt     # UserPromptSubmit hook
cartographer hook:pre-read   # PreToolUse Read hook
cartographer hook:pre-edit   # PreToolUse Edit/Write hook
cartographer hook:post-edit  # PostToolUse Edit/Write/Bash hook
cartographer hook:post-compact # PostCompact hook
```

## What It Stores

A minimal import map in one SQLite file — no embeddings, no vectors. The file is `~/.cartographer/cartographer.db`, or `$CARTOGRAPHER_HOME/cartographer.db` when that variable is set. Cartographer creates it on first use; nothing else has to be installed or running. The MCP server and the hooks all read the same file.

- **files**: `(project, file_path, language, symbols, content_hash, last_parsed_epoch)` — `symbols` is a JSON string of `Symbol[]`
- **imports**: `(project, source_path, target_path, specifier, symbols, is_dependency, updated_at_epoch)` — one row per source, target and specifier. Imports that share all three are stored as one edge carrying the symbols of each. `is_dependency` is false for a Rust `mod x;` declaration, which says where a child module lives without using it; such an edge still counts for dependents and the graph walk, but not for cycles.
- **file_search**: a full-text (FTS5) table over each file's path and symbol names

Graph queries are a breadth-first walk over `imports`, one query per hop in each direction, bounded by depth and result count.

`cartographer_index_project` and `cartographer_detect_changes` keep the index current the same way: they walk the project, re-parse every file whose content hash differs from the index, and remove files that are no longer on disk. Git is not consulted, so a pull, a checkout or a revert is picked up like any other change, and a project need not be a git repository.

Search cuts names into words at punctuation and wherever letters meet digits, so `utf8_decode` is found by `utf`, `8` or `decode`. Every word of a query must match, case is ignored, and results are ranked by BM25.

The file is a cache of what the parser found. A file written by an older Cartographer whose layout differs is emptied when it is opened, and `/cartographer:index` fills it again. A file written by a newer Cartographer is refused, with a message saying so, and left as it is: after an update the server and the hooks can briefly be different versions sharing the one file.

### Parse-only mode

`cartographer --parse-only` starts the server without opening the index. It then lists only the two tools that need none, `cartographer_parse_file` and `cartographer_uses_in_file`, and no resources, so a program driving it can tell from the list what it can use. The other eight tools are not offered, and calling one by name gets "tool not found". Mimir runs Cartographer this way and keeps its own index.

Every release ships one binary per platform, `cartographer-<platform>`.

## Development

```bash
cargo build              # Build (debug)
cargo build --release    # Build (release)
cargo run                # Run MCP server (stdio transport)
cargo test               # Run all tests
```

## Requirements

- **Language:** Rust (2021 edition)
- **MCP SDK:** rmcp with `#[tool_router]` / `#[tool_handler]` macros
- **Database:** SQLite, compiled into the binary (`rusqlite` with the `bundled` feature)
- **Tree-sitter:** 0.27 runtime. Six grammars compiled in; others loaded at runtime from the tree-sitter language pack or from `~/.cartographer/grammars` (ABI 13–15)
