//! A [SCIP](https://github.com/sourcegraph/scip) indexer for Vala, built on the
//! `vala` libvala bindings.
//!
//! Parsing and semantic analysis are done by the real Vala compiler, so
//! reference occurrences resolve exactly as the compiler resolves them. The
//! [`index`] entry point drives a [`vala::CodeContext`] over a set of source
//! files and emits a [`scip::types::Index`].
#![warn(missing_docs)]

mod indexer;
pub mod symbol;
mod tokens;

use std::path::{Path, PathBuf};

use scip::types::{Index, Metadata, ProtocolVersion, TextEncoding, ToolInfo};
use vala::{walk_source_file, CodeContext, Parser, Profile, SourceFile, SourceFileType};

pub use indexer::DocumentBuilder;
pub use symbol::ProjectPackage;

/// Options controlling an indexing run.
pub struct Options {
    /// The project package symbols from the indexed sources are attributed to.
    pub project: ProjectPackage,
    /// Absolute project root; document paths are recorded relative to it.
    pub project_root: PathBuf,
    /// Target profile (determines which standard packages are available).
    pub profile: Profile,
    /// External `.vapi` packages to resolve against (e.g. `"gtk+-3.0"`).
    pub packages: Vec<String>,
}

/// Diagnostics produced while analysing the sources.
#[derive(Debug, Default)]
pub struct Diagnostics {
    /// Number of errors libvala reported during analysis.
    pub errors: i32,
    /// Number of warnings libvala reported during analysis.
    pub warnings: i32,
}

/// Parse and check `sources`, then emit a SCIP index for them.
///
/// Returns the index together with the compiler diagnostics. An index is
/// produced even when there are errors (it covers whatever resolved), so the
/// caller decides whether to treat errors as fatal.
pub fn index(sources: &[PathBuf], opts: &Options) -> (Index, Diagnostics) {
    let inputs: Vec<(PathBuf, Option<String>)> = sources
        .iter()
        .map(|path| {
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            // `None` content makes libvala read the file from disk on demand.
            (canonical, None)
        })
        .collect();
    index_inputs(&inputs, opts)
}

/// Index in-memory sources. Each input is a `(path, content)` pair; the path is
/// used for the document's relative path and content is the source text. Useful
/// for tests and editor integrations where files are not on disk.
pub fn index_contents(sources: &[(PathBuf, String)], opts: &Options) -> (Index, Diagnostics) {
    let inputs: Vec<(PathBuf, Option<String>)> = sources
        .iter()
        .map(|(p, c)| (p.clone(), Some(c.clone())))
        .collect();
    index_inputs(&inputs, opts)
}

fn index_inputs(inputs: &[(PathBuf, Option<String>)], opts: &Options) -> (Index, Diagnostics) {
    let ctx = CodeContext::new();
    ctx.with_current(|ctx| {
        ctx.set_target_profile(opts.profile, true);
        for pkg in &opts.packages {
            if !ctx.add_external_package(pkg) {
                eprintln!("warning: package vapi not found: {pkg}");
            }
        }

        let mut files: Vec<(PathBuf, SourceFile)> = Vec::with_capacity(inputs.len());
        for (path, content) in inputs {
            let file = SourceFile::new(
                ctx,
                SourceFileType::Source,
                &path.to_string_lossy(),
                content.as_deref(),
            );
            ctx.add_source_file(&file);
            files.push((path.clone(), file));
        }

        Parser::new().parse(ctx);
        ctx.check();

        let report = ctx.report();
        let diagnostics = Diagnostics {
            errors: report.errors(),
            warnings: report.warnings(),
        };

        let documents = files
            .iter()
            .map(|(path, file)| {
                let mut builder = DocumentBuilder::new(&opts.project, file);
                walk_source_file(&mut builder, file);
                builder.finish(relative_path(path, &opts.project_root))
            })
            .collect();

        let index = Index {
            metadata: Some(metadata(opts)).into(),
            documents,
            ..Default::default()
        };
        (index, diagnostics)
    })
}

fn metadata(opts: &Options) -> Metadata {
    Metadata {
        version: ProtocolVersion::UnspecifiedProtocolVersion.into(),
        tool_info: Some(ToolInfo {
            name: "scip-vala".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            ..Default::default()
        })
        .into(),
        project_root: format!("file://{}", opts.project_root.display()),
        text_document_encoding: TextEncoding::UTF8.into(),
        ..Default::default()
    }
}

fn relative_path(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}
