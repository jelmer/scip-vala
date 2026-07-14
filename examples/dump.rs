//! Decode a `.scip` index and print its documents, occurrences and symbols in a
//! readable form. Useful for eyeballing indexer output.
//!
//! Run with: `cargo run -p scip-vala --example dump -- index.scip`

use std::env;

use protobuf::Message;
use scip::types::{Index, SymbolRole};

fn main() {
    let path = env::args().nth(1).expect("usage: dump <index.scip>");
    let bytes = std::fs::read(&path).expect("read index");
    let index = Index::parse_from_bytes(&bytes).expect("parse index");

    let meta = index.metadata.as_ref().expect("metadata");
    println!("project_root: {}", meta.project_root);
    if let Some(tool) = meta.tool_info.as_ref() {
        println!("tool: {} {}", tool.name, tool.version);
    }

    for doc in &index.documents {
        println!("\n# {} ({})", doc.relative_path, doc.language);

        println!("\n## occurrences");
        for occ in &doc.occurrences {
            let role = if occ.symbol_roles & SymbolRole::Definition as i32 != 0 {
                "def"
            } else {
                "ref"
            };
            println!(
                "  {role} {:?}  {:?}  {}",
                occ.range,
                occ.syntax_kind.enum_value_or_default(),
                occ.symbol
            );
        }

        println!("\n## symbols");
        for sym in &doc.symbols {
            println!("  {:?}  {}", sym.kind.enum_value_or_default(), sym.symbol);
            for line in &sym.documentation {
                for l in line.lines() {
                    println!("      | {l}");
                }
            }
        }
    }
}
