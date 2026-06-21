# scip-vala

A [SCIP](https://github.com/sourcegraph/scip) indexer for Vala, built on the
[`vala`](https://crates.io/crates/vala) libvala bindings.

Parsing and semantic analysis are done by the real Vala compiler, so reference
occurrences resolve exactly as the compiler resolves them. The indexer walks
each source file and emits definition and reference occurrences, plus a
`SymbolInformation` entry per declaration carrying its kind, a type signature for
hover, and any doc comment.

## Usage

```sh
scip-vala --pkg gtk+-3.0 --project-name myapp src/*.vala
```

This writes `index.scip` in the current directory. Useful flags:

- `--pkg PACKAGE` -- an external vapi to resolve against (repeatable)
- `--profile gobject|posix` -- target profile (default `gobject`)
- `--project-root DIR` -- document paths are recorded relative to it
- `--project-name` / `--project-version` -- recorded in emitted symbols
- `-o, --output FILE` -- output path (default `index.scip`)
- `--fail-on-error` -- exit non-zero on analysis errors without writing output

## Library

```rust
use std::path::PathBuf;
use scip_vala::{index, Options, ProjectPackage};
use vala::Profile;

let opts = Options {
    project: ProjectPackage {
        manager: "vala".into(),
        name: "myapp".into(),
        version: "1.0".into(),
    },
    project_root: PathBuf::from("."),
    profile: Profile::GObject,
    packages: vec!["gtk+-3.0".into()],
};
let (scip_index, diagnostics) = index(&[PathBuf::from("src/main.vala")], &opts);
```

## Status

Indexes namespaces, classes, interfaces, structs, enums, methods, fields,
properties, signals, constants and delegates, with definition occurrences and
resolved member-access references. Error domains and their codes are resolved at
reference sites but not yet emitted as definitions; enum members, local
variables and parameters are not yet indexed.

## License

LGPL-2.1-or-later, matching libvala.
