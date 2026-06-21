//! Walk a checked Vala source file and build a SCIP [`Document`].

use std::collections::{HashMap, HashSet};

use scip::types::{symbol_information::Kind, Document, Occurrence, SymbolInformation, SymbolRole};
use vala::{
    Cast, Class, CodeNode, Constant, Delegate, Enum, Field, Interface, MemberAccess, Method,
    Namespace, Property, Signal, SourceFile, SourceReference, Struct, Symbol, Variable, Visitor,
    Walker,
};

use crate::symbol::{scip_symbol, ProjectPackage};

/// Accumulates SCIP data for a single source file as the tree is walked.
pub struct DocumentBuilder<'a> {
    project: &'a ProjectPackage,
    /// Path used to decide whether a node belongs to the file being indexed.
    file_path: String,
    occurrences: Vec<Occurrence>,
    /// SymbolInformation keyed by SCIP symbol string, deduplicated across the
    /// (potentially many) occurrences of a definition.
    symbols: HashMap<String, SymbolInformation>,
}

impl<'a> DocumentBuilder<'a> {
    /// Create a builder for `file`, attributing project symbols to `project`.
    pub fn new(project: &'a ProjectPackage, file: &SourceFile) -> Self {
        DocumentBuilder {
            project,
            file_path: file.filename().unwrap_or_default(),
            occurrences: Vec::new(),
            symbols: HashMap::new(),
        }
    }

    /// Finish, producing the SCIP document. `relative_path` is the document path
    /// recorded in the index (typically relative to the project root).
    pub fn finish(self, relative_path: String) -> Document {
        // libvala reaches some declarations by more than one path during a walk
        // (a namespace's members appear both in the file's flat node list and
        // under the namespace), so the same occurrence can be recorded twice.
        // Collapse exact duplicates while preserving first-seen order.
        let mut seen = HashSet::new();
        let mut occurrences = Vec::with_capacity(self.occurrences.len());
        for occ in self.occurrences {
            let key = (occ.range.clone(), occ.symbol.clone(), occ.symbol_roles);
            if seen.insert(key) {
                occurrences.push(occ);
            }
        }

        let mut symbols: Vec<SymbolInformation> = self.symbols.into_values().collect();
        symbols.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        Document {
            language: "Vala".to_string(),
            relative_path,
            occurrences,
            symbols,
            ..Default::default()
        }
    }

    /// True if `node` was parsed from the file this builder indexes (as opposed
    /// to a package vapi pulled in as a dependency).
    fn in_file(&self, node: &CodeNode) -> bool {
        node.source_reference()
            .and_then(|r| r.file().filename())
            .map(|f| f == self.file_path)
            .unwrap_or(false)
    }

    /// A SCIP range `[startLine, startCol, endLine, endCol]`, 0-based, derived
    /// from a libvala (1-based) source reference.
    fn range(reference: &SourceReference) -> Vec<i32> {
        let begin = reference.begin();
        let end = reference.end();
        // libvala's end column is inclusive of the last character; SCIP's end is
        // exclusive, so add one.
        vec![begin.line - 1, begin.column - 1, end.line - 1, end.column]
    }

    fn record_definition(&mut self, sym: &Symbol, node: &CodeNode, kind: Kind) {
        if !self.in_file(node) {
            return;
        }
        let Some(reference) = node.source_reference() else {
            return;
        };
        let Some(symbol) = scip_symbol(sym, self.project) else {
            return;
        };

        self.occurrences.push(Occurrence {
            range: Self::range(&reference),
            symbol: symbol.clone(),
            symbol_roles: SymbolRole::Definition as i32,
            ..Default::default()
        });

        self.symbols
            .entry(symbol.clone())
            .or_insert_with(|| SymbolInformation {
                symbol,
                documentation: documentation(sym),
                kind: kind.into(),
                ..Default::default()
            });
    }

    /// Record a reference to `target`. `name_len` is the length of the member
    /// name as written; a member access's source reference spans the whole
    /// `receiver.member` expression, so the occurrence range is narrowed to just
    /// the trailing member name.
    fn record_reference(&mut self, target: &Symbol, reference: &SourceReference, name_len: usize) {
        let Some(symbol) = scip_symbol(target, self.project) else {
            return;
        };
        let mut range = Self::range(reference);
        // range is [start_line, start_col, end_line, end_col]; pull the start to
        // the member name when it lies on the end line.
        if range[2] == range[0] {
            range[1] = range[3] - name_len as i32;
        }
        self.occurrences.push(Occurrence {
            range,
            symbol,
            // No role bit set means this occurrence is a reference.
            ..Default::default()
        });
    }
}

impl Visitor for DocumentBuilder<'_> {
    fn visit_namespace(&mut self, w: &Walker, node: &Namespace) {
        // Skip the implicit root namespace, which has no name and no position.
        let sym: &Symbol = node.upcast_ref();
        if sym.name().is_some() {
            self.record_definition(sym, node.upcast_ref(), Kind::Namespace);
        }
        w.walk_children(node);
    }

    fn visit_class(&mut self, w: &Walker, node: &Class) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Class);
        w.walk_children(node);
    }

    fn visit_interface(&mut self, w: &Walker, node: &Interface) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Interface);
        w.walk_children(node);
    }

    fn visit_struct(&mut self, w: &Walker, node: &Struct) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Struct);
        w.walk_children(node);
    }

    fn visit_enum(&mut self, w: &Walker, node: &Enum) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Enum);
        w.walk_children(node);
    }

    fn visit_method(&mut self, w: &Walker, node: &Method) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Method);
        w.walk_children(node);
    }

    fn visit_field(&mut self, w: &Walker, node: &Field) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Field);
        w.walk_children(node);
    }

    fn visit_property(&mut self, w: &Walker, node: &Property) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Property);
        w.walk_children(node);
    }

    fn visit_signal(&mut self, w: &Walker, node: &Signal) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Event);
        w.walk_children(node);
    }

    fn visit_constant(&mut self, w: &Walker, node: &Constant) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Constant);
        w.walk_children(node);
    }

    fn visit_delegate(&mut self, w: &Walker, node: &Delegate) {
        self.record_definition(node.upcast_ref(), node.upcast_ref(), Kind::Delegate);
        w.walk_children(node);
    }

    fn visit_member_access(&mut self, w: &Walker, node: &MemberAccess) {
        let code_node: &CodeNode = node.upcast_ref();
        if self.in_file(code_node) {
            if let Some(reference) = code_node.source_reference() {
                let expr: &vala::Expression = node.upcast_ref();
                if let Some(target) = expr.symbol_reference() {
                    let name_len = node.member_name().map(|n| n.chars().count()).unwrap_or(0);
                    self.record_reference(&target, &reference, name_len);
                }
            }
        }
        w.walk_children(node);
    }
}

/// The SymbolInformation `kind` libvala assigns to a symbol is inferred at the
/// definition site; here we only need its documentation. Hover text (the type
/// signature) is appended ahead of any doc comment.
fn documentation(sym: &Symbol) -> Vec<String> {
    let mut docs = Vec::new();
    if let Some(sig) = signature(sym) {
        docs.push(format!("```vala\n{sig}\n```"));
    }
    if let Some(comment) = sym.comment().and_then(|c| c.content()) {
        let cleaned = clean_comment(&comment);
        if !cleaned.is_empty() {
            docs.push(cleaned);
        }
    }
    docs
}

/// Strip valadoc decoration from a raw comment: leading `*` on each line (as in
/// `/** ... */` blocks) and surrounding blank lines.
fn clean_comment(raw: &str) -> String {
    let lines: Vec<&str> = raw
        .lines()
        .map(|line| {
            let line = line.trim();
            line.strip_prefix('*').map(str::trim_start).unwrap_or(line)
        })
        .collect();

    let start = lines.iter().position(|l| !l.is_empty()).unwrap_or(0);
    let end = lines
        .iter()
        .rposition(|l| !l.is_empty())
        .map(|i| i + 1)
        .unwrap_or(0);
    lines[start..end].join("\n")
}

/// A short type signature for hover, where libvala exposes the relevant type.
fn signature(sym: &Symbol) -> Option<String> {
    let name = sym.full_name()?;
    if sym.is::<Method>() {
        let method = sym.clone().downcast::<Method>().ok()?;
        let ret = method
            .return_type()
            .and_then(|t| t.to_qualified_string())
            .unwrap_or_else(|| "void".to_string());
        Some(format!("{ret} {name} (...)"))
    } else if sym.is::<Property>() {
        let prop = sym.clone().downcast::<Property>().ok()?;
        let ty = prop.property_type().and_then(|t| t.to_qualified_string())?;
        Some(format!("{ty} {name}"))
    } else if sym.is::<Variable>() {
        // Fields, constants and other Variable subclasses.
        let var = sym.clone().downcast::<Variable>().ok()?;
        let ty = var.variable_type().and_then(|t| t.to_qualified_string())?;
        Some(format!("{ty} {name}"))
    } else {
        None
    }
}
