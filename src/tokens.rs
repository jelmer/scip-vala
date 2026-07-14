//! Lexical highlighting from libvala's scanner.
//!
//! The AST walk in [`crate::indexer`] only sees named declarations and use
//! sites, so it can classify identifiers but never reaches keywords, literals,
//! operators or punctuation -- those are not code nodes. libvala's [`Scanner`]
//! yields them as a flat token stream, which this module maps onto SCIP syntax
//! kinds.
//!
//! Identifier tokens are deliberately skipped: the scanner cannot tell a class
//! name from a local variable, whereas the semantic pass already resolves them.
//! Emitting both would put two occurrences with conflicting kinds on one range.
//!
//! Comments are not highlighted. libvala discards `//` and `/* */` outright, and
//! while a `/** ... */` doc comment survives, its source reference is a
//! zero-width point at the comment's start rather than its span -- too little to
//! build a range from. TODO: emit `SyntaxKind::Comment` if libvala ever reports
//! a real range for these.

use scip::types::{Occurrence, SyntaxKind};
use vala::{Scanner, SourceFile, TokenType};

/// An identifier token: where it sits and what it spells. libvala records only a
/// declaration's full span, so the name range has to be recovered by finding the
/// identifier that spells the symbol's name inside it.
#[derive(Debug)]
pub(crate) struct Identifier {
    /// 1-based `[start_line, start_col, end_line, end_col]`, end column inclusive.
    pos: [i32; 4],
    /// The identifier's text.
    text: String,
}

/// What a single scan of `file` yields: the highlight occurrences for tokens the
/// AST cannot reach, and every identifier token with its text.
pub(crate) struct Scanned {
    /// Highlight-only occurrences: keywords, literals, operators, punctuation.
    pub(crate) lexical: Vec<Occurrence>,
    /// Identifier tokens, in source order.
    identifiers: Vec<Identifier>,
}

/// Scan `file` once, collecting lexical highlight occurrences and identifiers.
pub(crate) fn scan(file: &SourceFile) -> Scanned {
    let scanner = Scanner::new(file);
    let mut lexical = Vec::new();
    let mut identifiers = Vec::new();
    // Identifier text is sliced out of the source line. Fetching that line per
    // token would re-cross the FFI boundary and re-split the line once for every
    // identifier on it, so hold the last one: tokens arrive in source order, so
    // a single slot catches every repeat.
    let mut cached: Option<(i32, Vec<char>)> = None;

    for token in scanner.tokens() {
        let pos = [
            token.begin.line,
            token.begin.column,
            token.end.line,
            token.end.column,
        ];

        if token.token_type == TokenType::Identifier {
            if let Some(text) = token_text(file, pos, &mut cached) {
                identifiers.push(Identifier { pos, text });
            }
            continue;
        }

        if let Some(kind) = syntax_kind_for(token.token_type) {
            lexical.push(occurrence(pos, kind));
        }
    }

    Scanned {
        lexical,
        identifiers,
    }
}

/// The source text a token spans, slicing it out of `cached` (the last line
/// fetched, refreshed on a miss). Only single-line tokens are resolved, which is
/// all an identifier can be.
fn token_text(
    file: &SourceFile,
    pos: [i32; 4],
    cached: &mut Option<(i32, Vec<char>)>,
) -> Option<String> {
    let [line, start_col, end_line, end_col] = pos;
    if line != end_line {
        return None;
    }
    if !matches!(cached, Some((cached_line, _)) if *cached_line == line) {
        // Columns count characters, not bytes, so index a char vector: a line may
        // hold multi-byte characters before the token.
        *cached = Some((line, file.source_line(line)?.chars().collect()));
    }
    let (_, chars) = cached.as_ref()?;

    // Columns are 1-based with an inclusive end.
    let from = (start_col - 1) as usize;
    let to = end_col as usize;
    if from >= chars.len() || to > chars.len() || from >= to {
        return None;
    }
    Some(chars[from..to].iter().collect())
}

impl Scanned {
    /// The position of `name` as declared within `span`: the first identifier
    /// token inside the declaration that spells the symbol's name.
    ///
    /// Taking the first identifier outright would not do -- in `public int count`
    /// the type `int` is an identifier token too, and it comes first.
    pub(crate) fn name_pos(&self, span: [i32; 4], name: &str) -> Option<[i32; 4]> {
        // Identifiers are in source order, so seek to the span's start rather
        // than scanning the whole file for every declaration.
        let start = self
            .identifiers
            .partition_point(|id| (id.pos[0], id.pos[1]) < (span[0], span[1]));
        self.identifiers[start..]
            .iter()
            // Stop at the end of the declaration: past it, nothing can match.
            .take_while(|id| (id.pos[0], id.pos[1]) <= (span[2], span[3]))
            .find(|id| id.text == name && within(span, id.pos))
            .map(|id| id.pos)
    }
}

/// True if the 1-based `inner` token position lies within `outer`.
fn within(outer: [i32; 4], inner: [i32; 4]) -> bool {
    (outer[0], outer[1]) <= (inner[0], inner[1]) && (outer[2], outer[3]) >= (inner[2], inner[3])
}

/// A highlight-only occurrence: no symbol, no role, just a range and a kind.
/// `pos` is libvala's 1-based `[start_line, start_col, end_line, end_col]` with
/// an inclusive end column; SCIP wants 0-based with an exclusive end.
fn occurrence(pos: [i32; 4], kind: SyntaxKind) -> Occurrence {
    Occurrence {
        range: vec![pos[0] - 1, pos[1] - 1, pos[2] - 1, pos[3]],
        syntax_kind: kind.into(),
        ..Default::default()
    }
}

/// The SCIP kind for a lexical token, or `None` for tokens the semantic pass
/// owns (identifiers) and for end-of-stream padding.
fn syntax_kind_for(token: TokenType) -> Option<SyntaxKind> {
    use TokenType as T;
    let kind = match token {
        // Identifiers are classified semantically; see the module docs.
        T::Identifier => return None,
        // `None` is libvala's unknown-token padding, not a Vala construct.
        T::None | T::Eof => return None,

        T::IntegerLiteral | T::RealLiteral => SyntaxKind::NumericLiteral,
        T::StringLiteral | T::TemplateStringLiteral | T::VerbatimStringLiteral => {
            SyntaxKind::StringLiteral
        }
        // SCIP's Regex* kinds describe the pieces of a pattern (escapes, wildcards)
        // and libvala hands the pattern over as one opaque token, so only the
        // surrounding `/` markers map cleanly; the body is lexically a string.
        T::OpenRegexLiteral | T::CloseRegexLiteral => SyntaxKind::RegexDelimiter,
        T::RegexLiteral => SyntaxKind::StringLiteral,
        T::CharacterLiteral => SyntaxKind::CharacterLiteral,
        T::True | T::False => SyntaxKind::BooleanLiteral,
        T::Null => SyntaxKind::IdentifierNull,

        T::OpenBrace
        | T::CloseBrace
        | T::OpenBracket
        | T::CloseBracket
        | T::OpenParens
        | T::CloseParens
        | T::OpenTemplate
        | T::CloseTemplate => SyntaxKind::PunctuationBracket,

        T::Comma | T::Semicolon | T::Colon | T::DoubleColon | T::Dot | T::Ellipsis | T::Hash => {
            SyntaxKind::PunctuationDelimiter
        }

        T::Assign
        | T::AssignAdd
        | T::AssignBitwiseAnd
        | T::AssignBitwiseOr
        | T::AssignBitwiseXor
        | T::AssignDiv
        | T::AssignMul
        | T::AssignPercent
        | T::AssignShiftLeft
        | T::AssignSub
        | T::BitwiseAnd
        | T::BitwiseOr
        | T::Carret
        | T::Div
        | T::Interr
        | T::Lambda
        | T::Minus
        | T::OpAnd
        | T::OpCoalescing
        | T::OpDec
        | T::OpEq
        | T::OpGe
        | T::OpGt
        | T::OpInc
        | T::OpLe
        | T::OpLt
        | T::OpNe
        | T::OpNeg
        | T::OpOr
        | T::OpPtr
        | T::OpShiftLeft
        | T::Percent
        | T::Plus
        | T::Star
        | T::Tilde => SyntaxKind::IdentifierOperator,

        // Everything remaining is a reserved word. Listing them explicitly (over
        // a catch-all) means a new libvala token type surfaces as a compile
        // error here rather than being silently mislabelled a keyword.
        T::Abstract
        | T::As
        | T::Async
        | T::Base
        | T::Break
        | T::Case
        | T::Catch
        | T::Class
        | T::Const
        | T::Construct
        | T::Continue
        | T::Default
        | T::Delegate
        | T::Delete
        | T::Do
        | T::Dynamic
        | T::Else
        | T::Enum
        | T::Ensures
        | T::Errordomain
        | T::Extern
        | T::Finally
        | T::For
        | T::Foreach
        | T::Get
        | T::If
        | T::In
        | T::Inline
        | T::Interface
        | T::Internal
        | T::Is
        | T::Lock
        | T::Namespace
        | T::New
        | T::Out
        | T::Override
        | T::Owned
        | T::Params
        | T::Partial
        | T::Private
        | T::Protected
        | T::Public
        | T::Ref
        | T::Requires
        | T::Return
        | T::Sealed
        | T::Set
        | T::Signal
        | T::Sizeof
        | T::Static
        | T::Struct
        | T::Switch
        | T::This
        | T::Throw
        | T::Throws
        | T::Try
        | T::Typeof
        | T::Unlock
        | T::Unowned
        | T::Using
        | T::Var
        | T::Virtual
        | T::Void
        | T::Volatile
        | T::Weak
        | T::While
        | T::With
        | T::Yield => SyntaxKind::Keyword,
    };
    Some(kind)
}
