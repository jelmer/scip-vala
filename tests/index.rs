//! End-to-end indexing tests driving the real compiler over in-memory sources.

use std::path::PathBuf;

use scip::types::{symbol_information::Kind, Document, SymbolRole, SyntaxKind};
use scip_vala::{index_contents, Options, ProjectPackage};
use vala::Profile;

fn opts() -> Options {
    Options {
        project: ProjectPackage {
            manager: "vala".to_string(),
            name: "test".to_string(),
            version: "0".to_string(),
        },
        project_root: PathBuf::from("/proj"),
        profile: Profile::GObject,
        packages: Vec::new(),
    }
}

fn index_one(name: &str, src: &str) -> Document {
    let path = PathBuf::from("/proj").join(name);
    let (index, diags) = index_contents(&[(path, src.to_string())], &opts());
    assert_eq!(diags.errors, 0, "source should type-check: {src}");
    assert_eq!(index.documents.len(), 1);
    index.documents.into_iter().next().unwrap()
}

fn defs(doc: &Document) -> Vec<(&str, Vec<i32>)> {
    doc.occurrences
        .iter()
        .filter(|o| o.symbol_roles & SymbolRole::Definition as i32 != 0)
        .map(|o| (o.symbol.as_str(), o.range.clone()))
        .collect()
}

fn refs(doc: &Document) -> Vec<(&str, Vec<i32>)> {
    doc.occurrences
        .iter()
        .filter(|o| o.symbol_roles & SymbolRole::Definition as i32 == 0)
        .map(|o| (o.symbol.as_str(), o.range.clone()))
        .collect()
}

#[test]
fn class_field_and_method_definitions() {
    let src = "\
class Counter {
    public int count;
    public void increment () {
        this.count = this.count + 1;
    }
}
";
    let doc = index_one("counter.vala", src);

    assert_eq!(doc.language, "Vala");
    assert_eq!(doc.relative_path, "counter.vala");

    // A definition's range covers just the name; the declaration span goes in
    // enclosing_range.
    let defs = defs(&doc);
    assert!(defs.contains(&("scip-vala vala test 0 Counter#", vec![0, 6, 0, 13])));
    assert!(defs.contains(&("scip-vala vala test 0 Counter#count.", vec![1, 15, 1, 20])));
    assert!(defs.contains(&(
        "scip-vala vala test 0 Counter#increment().",
        vec![2, 16, 2, 25]
    )));

    let counter = doc
        .occurrences
        .iter()
        .find(|o| o.symbol == "scip-vala vala test 0 Counter#")
        .expect("Counter definition");
    assert_eq!(counter.enclosing_range, vec![0, 0, 0, 13]);
}

#[test]
fn member_access_resolves_to_field_definition() {
    let src = "\
class Counter {
    public int count;
    public void increment () {
        this.count = this.count + 1;
    }
}
";
    let doc = index_one("counter.vala", src);
    let refs = refs(&doc);

    // `this.count` appears twice as a member access; each resolves to the field
    // and its range covers just the `count` member name.
    let count_refs: Vec<_> = refs
        .iter()
        .filter(|(s, _)| *s == "scip-vala vala test 0 Counter#count.")
        .collect();
    assert_eq!(count_refs.len(), 2, "two references to Counter.count");
    // `this.count` starts at column 8/21; the narrowed ref starts 5 columns in.
    assert_eq!(count_refs[0].1, vec![3, 13, 3, 18]);
    assert_eq!(count_refs[1].1, vec![3, 26, 3, 31]);
}

#[test]
fn occurrences_are_not_duplicated_across_namespaces() {
    let src = "\
namespace N {
    class Foo {
        public int x;
    }
}
";
    let doc = index_one("n.vala", src);
    let defs = defs(&doc);

    let foo: Vec<_> = defs
        .iter()
        .filter(|(s, _)| *s == "scip-vala vala test 0 N/Foo#")
        .collect();
    assert_eq!(foo.len(), 1, "Foo defined exactly once: {defs:?}");

    assert!(defs.contains(&("scip-vala vala test 0 N/", vec![0, 10, 0, 11])));
}

#[test]
fn symbol_information_carries_kind_and_hover() {
    let src = "\
class Box {
    public int width;
    public int area () { return this.width; }
}
";
    let doc = index_one("box.vala", src);

    let field = doc
        .symbols
        .iter()
        .find(|s| s.symbol == "scip-vala vala test 0 Box#width.")
        .expect("field symbol present");
    assert_eq!(field.kind.enum_value_or_default(), Kind::Field);
    assert_eq!(field.documentation, vec!["```vala\nint Box.width\n```"]);

    let method = doc
        .symbols
        .iter()
        .find(|s| s.symbol == "scip-vala vala test 0 Box#area().")
        .expect("method symbol present");
    assert_eq!(method.kind.enum_value_or_default(), Kind::Method);
}

#[test]
fn doc_comment_is_attached_and_cleaned() {
    let src = "\
/**
 * A widget.
 */
public class Widget {
}
";
    let doc = index_one("widget.vala", src);
    let widget = doc
        .symbols
        .iter()
        .find(|s| s.symbol == "scip-vala vala test 0 Widget#")
        .expect("class symbol present");
    assert_eq!(widget.documentation, vec!["A widget.".to_string()]);
}

fn def_symbols(doc: &Document) -> Vec<&str> {
    doc.occurrences
        .iter()
        .filter(|o| o.symbol_roles & SymbolRole::Definition as i32 != 0)
        .map(|o| o.symbol.as_str())
        .collect()
}

#[test]
fn declaration_kinds_each_get_a_definition() {
    // Interface, struct, enum, property, signal, constant and delegate each have
    // a dedicated visitor; assert every one yields a definition with the right
    // kind and symbol suffix.
    let src = "\
public delegate int Op (int a);
public interface Drawable {
    public abstract void draw ();
}
public struct Point {
    public int x;
}
public enum Direction {
    NORTH
}
public class Gadget {
    public const int LIMIT = 10;
    public int level { get; set; }
    public signal void changed ();
}
";
    let doc = index_one("kinds.vala", src);
    let defs = def_symbols(&doc);

    // Type group -> `#` suffix.
    assert!(defs.contains(&"scip-vala vala test 0 Op#"), "{defs:?}");
    assert!(
        defs.contains(&"scip-vala vala test 0 Drawable#"),
        "{defs:?}"
    );
    assert!(defs.contains(&"scip-vala vala test 0 Point#"), "{defs:?}");
    assert!(
        defs.contains(&"scip-vala vala test 0 Direction#"),
        "{defs:?}"
    );
    // Method group -> `().` suffix (methods and signals).
    assert!(
        defs.contains(&"scip-vala vala test 0 Drawable#draw()."),
        "{defs:?}"
    );
    assert!(
        defs.contains(&"scip-vala vala test 0 Gadget#changed()."),
        "{defs:?}"
    );
    // Term group -> `.` suffix (fields, properties, constants).
    assert!(defs.contains(&"scip-vala vala test 0 Point#x."), "{defs:?}");
    assert!(
        defs.contains(&"scip-vala vala test 0 Gadget#LIMIT."),
        "{defs:?}"
    );
    assert!(
        defs.contains(&"scip-vala vala test 0 Gadget#level."),
        "{defs:?}"
    );

    // Kinds on the SymbolInformation entries.
    let kind_of = |sym: &str| {
        doc.symbols
            .iter()
            .find(|s| s.symbol == sym)
            .map(|s| s.kind.enum_value_or_default())
    };
    assert_eq!(
        kind_of("scip-vala vala test 0 Drawable#"),
        Some(Kind::Interface)
    );
    assert_eq!(kind_of("scip-vala vala test 0 Point#"), Some(Kind::Struct));
    assert_eq!(
        kind_of("scip-vala vala test 0 Direction#"),
        Some(Kind::Enum)
    );
    assert_eq!(kind_of("scip-vala vala test 0 Op#"), Some(Kind::Delegate));
    assert_eq!(
        kind_of("scip-vala vala test 0 Gadget#LIMIT."),
        Some(Kind::Constant)
    );
    assert_eq!(
        kind_of("scip-vala vala test 0 Gadget#level."),
        Some(Kind::Property)
    );
    assert_eq!(
        kind_of("scip-vala vala test 0 Gadget#changed()."),
        Some(Kind::Event)
    );
}

/// The syntax kind of the first occurrence of `sym` playing the given role.
fn syntax_kind_of(doc: &Document, sym: &str, definition: bool) -> SyntaxKind {
    doc.occurrences
        .iter()
        .find(|o| {
            o.symbol == sym && (o.symbol_roles & SymbolRole::Definition as i32 != 0) == definition
        })
        .unwrap_or_else(|| {
            panic!(
                "no {} occurrence of {sym}",
                if definition {
                    "definition"
                } else {
                    "reference"
                }
            )
        })
        .syntax_kind
        .enum_value_or_default()
}

#[test]
fn definitions_carry_syntax_kinds() {
    let src = "\
namespace N {
    public enum Direction {
        NORTH
    }
    public class Gadget {
        public const int LIMIT = 10;
        public int level { get; set; }
        public int count;
        public signal void changed ();
        public void run () {
        }
    }
}
";
    let doc = index_one("kinds.vala", src);
    let def = |sym: &str| syntax_kind_of(&doc, sym, true);

    assert_eq!(
        def("scip-vala vala test 0 N/"),
        SyntaxKind::IdentifierNamespace
    );
    assert_eq!(
        def("scip-vala vala test 0 N/Gadget#"),
        SyntaxKind::IdentifierType
    );
    assert_eq!(
        def("scip-vala vala test 0 N/Direction#"),
        SyntaxKind::IdentifierType
    );
    // Methods and signals get the definition-specific function kind.
    assert_eq!(
        def("scip-vala vala test 0 N/Gadget#run()."),
        SyntaxKind::IdentifierFunctionDefinition
    );
    assert_eq!(
        def("scip-vala vala test 0 N/Gadget#changed()."),
        SyntaxKind::IdentifierFunctionDefinition
    );
    assert_eq!(
        def("scip-vala vala test 0 N/Gadget#LIMIT."),
        SyntaxKind::IdentifierConstant
    );
    assert_eq!(
        def("scip-vala vala test 0 N/Direction#NORTH."),
        SyntaxKind::IdentifierConstant
    );
    // Fields and properties are plain identifiers.
    assert_eq!(
        def("scip-vala vala test 0 N/Gadget#count."),
        SyntaxKind::Identifier
    );
    assert_eq!(
        def("scip-vala vala test 0 N/Gadget#level."),
        SyntaxKind::Identifier
    );
}

#[test]
fn references_get_the_reference_flavoured_syntax_kind() {
    // A call site must be IdentifierFunction, not IdentifierFunctionDefinition:
    // SCIP distinguishes the two and the definition variant is reserved for the
    // declaration.
    let src = "\
public class Runner {
    public int n;
    public void go () {
    }
    public void start () {
        this.go ();
        this.n = 1;
    }
}
";
    let doc = index_one("runner.vala", src);

    assert_eq!(
        syntax_kind_of(&doc, "scip-vala vala test 0 Runner#go().", false),
        SyntaxKind::IdentifierFunction
    );
    assert_eq!(
        syntax_kind_of(&doc, "scip-vala vala test 0 Runner#go().", true),
        SyntaxKind::IdentifierFunctionDefinition
    );
    assert_eq!(
        syntax_kind_of(&doc, "scip-vala vala test 0 Runner#n.", false),
        SyntaxKind::Identifier
    );
}

/// Occurrences carrying no symbol: the lexical highlights from the scanner.
fn lexical(doc: &Document) -> Vec<(SyntaxKind, Vec<i32>)> {
    doc.occurrences
        .iter()
        .filter(|o| o.symbol.is_empty())
        .map(|o| (o.syntax_kind.enum_value_or_default(), o.range.clone()))
        .collect()
}

#[test]
fn keywords_literals_and_punctuation_are_highlighted() {
    let src = "\
public class Lex {
    public void go () {
        int n = 42;
        string s = \"hi\";
        bool b = true;
    }
}
";
    let doc = index_one("lex.vala", src);
    let lex = lexical(&doc);
    let kinds: Vec<SyntaxKind> = lex.iter().map(|(k, _)| *k).collect();

    // `public` on line 1 survives: it sits outside the (name-only) definition
    // range, which is the whole point of narrowing those.
    assert!(
        lex.contains(&(SyntaxKind::Keyword, vec![0, 0, 0, 6])),
        "expected `public` keyword, got {lex:?}"
    );
    assert!(
        lex.contains(&(SyntaxKind::Keyword, vec![0, 7, 0, 12])),
        "expected `class` keyword, got {lex:?}"
    );

    assert!(kinds.contains(&SyntaxKind::NumericLiteral), "{lex:?}");
    assert!(kinds.contains(&SyntaxKind::StringLiteral), "{lex:?}");
    assert!(kinds.contains(&SyntaxKind::BooleanLiteral), "{lex:?}");
    assert!(kinds.contains(&SyntaxKind::PunctuationBracket), "{lex:?}");
    assert!(kinds.contains(&SyntaxKind::PunctuationDelimiter), "{lex:?}");
    assert!(kinds.contains(&SyntaxKind::IdentifierOperator), "{lex:?}");

    // The scanner must not emit bare identifiers: those are the semantic pass's,
    // and two occurrences on one range would carry conflicting kinds.
    assert!(
        !kinds.contains(&SyntaxKind::Identifier),
        "scanner leaked an identifier: {lex:?}"
    );
}

#[test]
fn definition_range_is_the_name_not_the_type() {
    // `public int count;` has an identifier token for the type as well as the
    // name, and the type comes first. The definition must land on `count`.
    let src = "\
class Box {
    public int count;
}
";
    let doc = index_one("box.vala", src);

    let count = doc
        .occurrences
        .iter()
        .find(|o| o.symbol == "scip-vala vala test 0 Box#count.")
        .expect("count definition");
    // `count` starts at column 15, not column 11 where `int` starts.
    assert_eq!(count.range, vec![1, 15, 1, 20]);
    assert_eq!(count.enclosing_range, vec![1, 4, 1, 20]);
}

#[test]
fn synthesised_symbols_are_not_indexed() {
    // libvala gives `int p { get; set; }` a backing field `_p` that appears
    // nowhere in the source. It has no name to navigate to, and indexing it used
    // to emit the whole declaration span -- which then overlapped the property's
    // own occurrences and swallowed the `public`/`get`/`set` keywords.
    let src = "\
class C {
    public int p { get; set; }
}
";
    let doc = index_one("prop.vala", src);

    let syms = def_symbols(&doc);
    assert!(
        !syms.iter().any(|s| s.ends_with("C#_p.")),
        "backing field should not be indexed: {syms:?}"
    );
    assert!(syms.contains(&"scip-vala vala test 0 C#p."), "{syms:?}");

    // No occurrence may be nested inside another: a range covering a token would
    // mean two conflicting kinds on one span.
    let ranges: Vec<&Vec<i32>> = doc.occurrences.iter().map(|o| &o.range).collect();
    for (i, a) in ranges.iter().enumerate() {
        for b in ranges.iter().skip(i + 1) {
            let overlaps = (a[0], a[1]) < (b[2], b[3]) && (b[0], b[1]) < (a[2], a[3]) && a != b;
            assert!(!overlaps, "overlapping occurrences: {a:?} and {b:?}");
        }
    }

    // The property's own keywords survive.
    let lex = lexical(&doc);
    assert!(
        lex.contains(&(SyntaxKind::Keyword, vec![1, 4, 1, 10])),
        "expected `public` keyword, got {lex:?}"
    );
}

#[test]
fn occurrences_are_in_document_order() {
    let src = "\
public class Ord {
    public int a;
    public int b;
}
";
    let doc = index_one("ord.vala", src);
    let ranges: Vec<&Vec<i32>> = doc.occurrences.iter().map(|o| &o.range).collect();
    let mut sorted = ranges.clone();
    sorted.sort();
    assert_eq!(ranges, sorted, "occurrences must be sorted by position");
}

#[test]
fn enum_values_and_error_codes_get_definitions() {
    // Enum members and error codes reach the indexer through their own visitor
    // hooks; without them these declarations had references pointing at a
    // definition that was never recorded.
    let src = "\
public enum Direction {
    NORTH
}
public errordomain MyError {
    BAD
}
";
    let doc = index_one("members.vala", src);
    let defs = def_symbols(&doc);

    assert!(
        defs.contains(&"scip-vala vala test 0 Direction#NORTH."),
        "enum value definition missing: {defs:?}"
    );
    assert!(
        defs.contains(&"scip-vala vala test 0 MyError#"),
        "error domain definition missing: {defs:?}"
    );
    assert!(
        defs.contains(&"scip-vala vala test 0 MyError#BAD."),
        "error code definition missing: {defs:?}"
    );

    let kind_of = |sym: &str| {
        doc.symbols
            .iter()
            .find(|s| s.symbol == sym)
            .map(|s| s.kind.enum_value_or_default())
    };
    assert_eq!(
        kind_of("scip-vala vala test 0 Direction#NORTH."),
        Some(Kind::EnumMember)
    );
    assert_eq!(
        kind_of("scip-vala vala test 0 MyError#BAD."),
        Some(Kind::EnumMember)
    );
}

#[test]
fn error_domain_references_are_typed_and_codes_are_constants() {
    // Error domains resolve through the type branch and error codes through the
    // enum-member branch; neither may fall through to UnspecifiedSyntaxKind.
    let src = "\
public errordomain MyError {
    BAD
}
public class User {
    public void go () throws MyError {
        throw new MyError.BAD (\"x\");
    }
}
";
    let doc = index_one("err.vala", src);

    assert_eq!(
        syntax_kind_of(&doc, "scip-vala vala test 0 MyError#", false),
        SyntaxKind::IdentifierType
    );
    assert_eq!(
        syntax_kind_of(&doc, "scip-vala vala test 0 MyError#BAD.", false),
        SyntaxKind::IdentifierConstant
    );
}

#[test]
fn references_to_external_package_symbols_are_attributed_to_that_package() {
    // `stdout` is a GLib symbol; referencing it must produce an occurrence whose
    // symbol is scoped to the external GLib package, not the project.
    let src = "\
public class Greeter {
    public void hi () {
        GLib.stdout.printf (\"hi\");
    }
}
";
    let doc = index_one("greeter.vala", src);

    let external: Vec<&str> = doc
        .occurrences
        .iter()
        .map(|o| o.symbol.as_str())
        .filter(|s| s.contains("vala-vapi"))
        .collect();
    // The full symbol pins the synthetic package: manager `vala-vapi`, name from
    // the top-level namespace (`GLib`), and version `.`.
    assert!(
        external.contains(&"scip-vala vala-vapi GLib . GLib/stdout."),
        "expected the GLib.stdout reference, got {external:?}"
    );
}

#[test]
fn error_code_references_use_the_term_suffix() {
    // An error code (e.g. `MyError.BAD`) resolves through the Term branch of the
    // suffix classifier; assert the reference carries the `.` term suffix.
    let src = "\
public errordomain MyError {
    BAD
}
public class User {
    public void go () throws MyError {
        throw new MyError.BAD (\"x\");
    }
}
";
    let doc = index_one("err.vala", src);
    let refs = refs(&doc);
    let syms: Vec<&str> = refs.iter().map(|(s, _)| *s).collect();
    assert!(
        syms.contains(&"scip-vala vala test 0 MyError#BAD."),
        "expected MyError.BAD term reference, got {syms:?}"
    );
    // The error domain itself resolves through the Type branch (`#`).
    assert!(
        syms.contains(&"scip-vala vala test 0 MyError#"),
        "expected MyError type reference, got {syms:?}"
    );
}

#[test]
fn nodes_from_other_files_are_excluded() {
    // Two files; the indexed document for `a.vala` must not contain definitions
    // belonging to `b.vala`.
    let a = (
        PathBuf::from("/proj/a.vala"),
        "public class A { public int ax; }".to_string(),
    );
    let b = (
        PathBuf::from("/proj/b.vala"),
        "public class B { public int bx; }".to_string(),
    );
    let (index, diags) = index_contents(&[a, b], &opts());
    assert_eq!(diags.errors, 0);

    let doc_a = index
        .documents
        .iter()
        .find(|d| d.relative_path == "a.vala")
        .expect("a.vala document");
    let syms = def_symbols(doc_a);
    assert!(syms.contains(&"scip-vala vala test 0 A#"), "{syms:?}");
    assert!(
        !syms.iter().any(|s| s.contains("B#") || s.contains("bx")),
        "a.vala leaked b.vala symbols: {syms:?}"
    );
}

#[test]
fn metadata_records_tool_and_root() {
    let doc_src = "class M {}";
    let (index, _) = index_contents(
        &[(PathBuf::from("/proj/m.vala"), doc_src.to_string())],
        &opts(),
    );
    let meta = index.metadata.as_ref().expect("metadata present");
    assert_eq!(meta.project_root, "file:///proj");
    assert_eq!(
        meta.text_document_encoding.enum_value_or_default(),
        scip::types::TextEncoding::UTF8
    );
    let tool = meta.tool_info.as_ref().expect("tool info present");
    assert_eq!(tool.name, "scip-vala");
    assert_eq!(tool.version, env!("CARGO_PKG_VERSION"));
}

#[test]
fn file_based_index_reads_from_disk() {
    // Exercise the file-reading `index` entry point (not `index_contents`).
    let dir = std::env::temp_dir().join(format!("scip-vala-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("disk.vala");
    std::fs::write(&path, "public class OnDisk { public int n; }").unwrap();

    let opts = Options {
        project: ProjectPackage {
            manager: "vala".to_string(),
            name: "test".to_string(),
            version: "0".to_string(),
        },
        project_root: dir.canonicalize().unwrap(),
        profile: Profile::GObject,
        packages: Vec::new(),
    };
    let (index, diags) = scip_vala::index(&[path], &opts);
    std::fs::remove_dir_all(&dir).ok();

    assert_eq!(diags.errors, 0);
    let doc = &index.documents[0];
    assert_eq!(doc.relative_path, "disk.vala");
    let syms = def_symbols(doc);
    assert!(syms.contains(&"scip-vala vala test 0 OnDisk#"), "{syms:?}");
    assert!(
        syms.contains(&"scip-vala vala test 0 OnDisk#n."),
        "{syms:?}"
    );
}
