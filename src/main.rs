//! Command-line SCIP indexer for Vala.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser as ClapParser, ValueEnum};
use scip_vala::{index, Options, ProjectPackage};
use vala::Profile;

#[derive(Copy, Clone, Debug, ValueEnum)]
enum ProfileArg {
    /// GObject profile (glib-2.0, gobject-2.0).
    Gobject,
    /// Minimal POSIX/libc profile.
    Posix,
}

impl From<ProfileArg> for Profile {
    fn from(value: ProfileArg) -> Self {
        match value {
            ProfileArg::Gobject => Profile::GObject,
            ProfileArg::Posix => Profile::Posix,
        }
    }
}

#[derive(ClapParser, Debug)]
#[command(name = "scip-vala", about = "Generate a SCIP index for Vala sources")]
struct Args {
    /// Vala source files to index.
    #[arg(required = true, value_name = "FILE")]
    sources: Vec<PathBuf>,

    /// External vapi packages to resolve against (repeatable).
    #[arg(long = "pkg", value_name = "PACKAGE")]
    packages: Vec<String>,

    /// Target profile.
    #[arg(long, value_enum, default_value_t = ProfileArg::Gobject)]
    profile: ProfileArg,

    /// Project root; document paths are recorded relative to it.
    #[arg(long, default_value = ".")]
    project_root: PathBuf,

    /// Project name recorded in emitted symbols.
    #[arg(long, default_value = "vala-project")]
    project_name: String,

    /// Project version recorded in emitted symbols.
    #[arg(long, default_value = ".")]
    project_version: String,

    /// Output index path.
    #[arg(short, long, default_value = "index.scip")]
    output: PathBuf,

    /// Treat analysis errors as fatal (exit non-zero without writing output).
    #[arg(long)]
    fail_on_error: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();

    let project_root = args
        .project_root
        .canonicalize()
        .unwrap_or(args.project_root.clone());

    let opts = Options {
        project: ProjectPackage {
            manager: "vala".to_string(),
            name: args.project_name,
            version: args.project_version,
        },
        project_root,
        profile: args.profile.into(),
        packages: args.packages,
    };

    let (index, diagnostics) = index(&args.sources, &opts);

    eprintln!(
        "analysed {} file(s): {} error(s), {} warning(s)",
        args.sources.len(),
        diagnostics.errors,
        diagnostics.warnings
    );

    if args.fail_on_error && diagnostics.errors > 0 {
        eprintln!("aborting: errors present and --fail-on-error set");
        return ExitCode::FAILURE;
    }

    match scip::write_message_to_file(&args.output, index) {
        Ok(()) => {
            eprintln!("wrote {}", args.output.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("failed to write {}: {e}", args.output.display());
            ExitCode::FAILURE
        }
    }
}
