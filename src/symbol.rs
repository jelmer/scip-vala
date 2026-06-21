//! Mapping libvala [`Symbol`]s to SCIP symbol identifiers.
//!
//! A SCIP symbol is a structured string: `scheme manager package version
//! descriptors...`. We derive the descriptor chain by walking a libvala
//! symbol's `parent_symbol` links up to the root namespace, tagging each level
//! with the SCIP descriptor suffix that matches its kind.
//!
//! Symbols declared in the project under analysis are scoped to the project's
//! package; symbols that come from an external `.vapi` are scoped to a synthetic
//! package named after their top-level namespace, so cross-package references
//! still get a stable, shareable identifier.

use scip::types::{descriptor::Suffix, Descriptor, Package, Symbol as ScipSymbol};
use vala::{
    Cast, Class, Constant, Delegate, Enum, EnumValue, ErrorCode, ErrorDomain, Field, Interface,
    Method, Namespace, Property, Signal, Struct, Symbol, TypeParameter,
};

/// The SCIP `scheme` we emit for every Vala symbol.
pub const SCHEME: &str = "scip-vala";

/// Identifies the project being indexed, used as the SCIP package for symbols
/// that originate from the project's own sources.
#[derive(Debug, Clone)]
pub struct ProjectPackage {
    /// Package manager (e.g. `"vala"`; SCIP requires a non-empty manager).
    pub manager: String,
    /// Project/package name.
    pub name: String,
    /// Project version.
    pub version: String,
}

impl ProjectPackage {
    fn to_scip(&self) -> Package {
        Package {
            manager: self.manager.clone(),
            name: self.name.clone(),
            version: self.version.clone(),
            ..Default::default()
        }
    }
}

/// The SCIP descriptor suffix that fits a given libvala symbol, or `None` if the
/// symbol has no name we can address (e.g. anonymous scopes).
fn suffix_for(sym: &Symbol) -> Option<Suffix> {
    if sym.is::<Namespace>() {
        Some(Suffix::Namespace)
    } else if sym.is::<Class>()
        || sym.is::<Interface>()
        || sym.is::<Struct>()
        || sym.is::<Enum>()
        || sym.is::<ErrorDomain>()
        || sym.is::<Delegate>()
    {
        Some(Suffix::Type)
    } else if sym.is::<TypeParameter>() {
        Some(Suffix::TypeParameter)
    } else if sym.is::<Method>() || sym.is::<Signal>() {
        Some(Suffix::Method)
    } else if sym.is::<Field>()
        || sym.is::<Property>()
        || sym.is::<Constant>()
        || sym.is::<EnumValue>()
        || sym.is::<ErrorCode>()
    {
        Some(Suffix::Term)
    } else {
        None
    }
}

/// Build the descriptor chain for `sym`, outermost first. Returns `None` if any
/// link in the chain (including `sym`) is unnameable.
fn descriptors(sym: &Symbol) -> Option<Vec<Descriptor>> {
    let mut chain = Vec::new();
    let mut current = Some(sym.clone());
    while let Some(s) = current {
        let name = s.name();
        // The root namespace is anonymous; stop there without emitting it.
        let Some(name) = name else { break };
        let suffix = suffix_for(&s)?;
        chain.push(Descriptor {
            name,
            suffix: suffix.into(),
            ..Default::default()
        });
        current = s.parent_symbol();
    }
    if chain.is_empty() {
        return None;
    }
    chain.reverse();
    Some(chain)
}

/// The top-level (outermost non-root) name of `sym`, used to name the synthetic
/// package for external symbols.
fn top_level_name(sym: &Symbol) -> Option<String> {
    let mut last = None;
    let mut current = Some(sym.clone());
    while let Some(s) = current {
        if let Some(n) = s.name() {
            last = Some(n);
        }
        current = s.parent_symbol();
    }
    last
}

/// Produce the SCIP symbol string for `sym`, given the project package symbols
/// from the project's own sources are attributed to. Returns `None` for symbols
/// that cannot be addressed globally (the caller should fall back to a `local`
/// symbol for those).
pub fn scip_symbol(sym: &Symbol, project: &ProjectPackage) -> Option<String> {
    let descriptors = descriptors(sym)?;

    let package = if sym.is_external_package() {
        Package {
            manager: "vala-vapi".to_string(),
            name: top_level_name(sym).unwrap_or_else(|| "unknown".to_string()),
            version: ".".to_string(),
            ..Default::default()
        }
    } else {
        project.to_scip()
    };

    let symbol = ScipSymbol {
        scheme: SCHEME.to_string(),
        package: Some(package).into(),
        descriptors,
        ..Default::default()
    };
    Some(scip::symbol::format_symbol(symbol))
}
