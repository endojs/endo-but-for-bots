//! The abstract-syntax-tree model, mirroring XS's `txNode` kinds and
//! layouts from `c/moddable/xs/sources/xsScript.h` at the oracle pin
//! (design § roadmap row 5; Design Decisions 4 and 5).
//!
//! This is **not** a "nicer" AST: the scoper and coder downstream are
//! held to byte-identity against XS, and the exact tree shapes — which
//! node kind XS synthesizes for each construct, the order of a node's
//! child slots, and the parser flags stamped onto a node — are the spec.
//! So a node here carries the same `token` (its `description->token`),
//! the same `line`, the same `flags` bits, and its children in XS's own
//! slot order.
//!
//! XS builds the tree on a pointer stack (`fxPushNode` / `fxPopNode` /
//! `fxPushNodeStruct`, `xsSyntaxical.c`). A stack slot — and therefore a
//! node's child slot — is one of four things, captured by [`Item`]: a
//! real node, a bare symbol (XS's `fxPushSymbol`, aliased into a
//! `txNode*` slot), a `NULL` placeholder (`fxPushNULL`), or a node list
//! (`fxPushNodeList`, a `txNodeList` with the `XS_NO_TOKEN` description).
//! We model those four cases explicitly rather than reproduce the C
//! pointer-aliasing trick.

use crate::token::Token;
#[cfg(test)]
use ironhorse_text::SymbolName;

/// The parser-flag bits XS stamps onto nodes (`xsScript.h` `enum`). Only
/// the bits the expression grammar sets are named here; the rest arrive
/// with the scoper/coder stages. Values are XS's exact bit positions so
/// a node's `flags` word matches XS.
pub mod flags {
    /// `mxCFlag` — host (`@`) mode. (bit 0)
    pub const C: u32 = 1 << 0;
    /// `mxStringErrorFlag` — a template/string cooked value that carries an
    /// illegal escape sequence. In a tagged template the cooked slot becomes
    /// `undefined` (the raw slot is still emitted); anywhere else `fxStringNodeCode`
    /// turns it into a SyntaxError. (bit 1)
    pub const STRING_ERROR: u32 = 1 << 1;
    /// `mxEvalFlag`. (bit 2)
    pub const EVAL: u32 = 1 << 2;
    /// `mxStringLegacyFlag` — bit 2 in its **String-node** meaning: the
    /// string carried a legacy (non-simple) octal escape or `\8`/`\9`, a
    /// sloppy-mode-only allowance. `fxStringNodeHoist` upgrades it to
    /// `STRING_ERROR` (a SyntaxError) when the enclosing scope is strict.
    /// Reuses bit 2 exactly as XS does — a String node never carries
    /// `EVAL`, so the two never collide on one node.
    pub const STRING_LEGACY: u32 = 1 << 2;
    /// `mxProgramFlag` — set while parsing a Script goal (not a Module).
    /// (bit 3)
    pub const PROGRAM: u32 = 1 << 3;
    /// `mxStrictFlag`. (bit 4)
    pub const STRICT: u32 = 1 << 4;
    /// `mxSuperFlag`. (bit 5)
    pub const SUPER: u32 = 1 << 5;
    /// `mxTargetFlag`. (bit 6)
    pub const TARGET: u32 = 1 << 6;
    /// `mxArgumentsFlag`. (bit 7)
    pub const ARGUMENTS: u32 = 1 << 7;
    /// `mxArrowFlag`. (bit 8)
    pub const ARROW: u32 = 1 << 8;
    /// `mxAsyncFlag`. (bit 9)
    pub const ASYNC: u32 = 1 << 9;
    /// `mxAwaitingFlag`. (bit 10)
    pub const AWAITING: u32 = 1 << 10;
    /// `mxBaseFlag`. (bit 11)
    pub const BASE: u32 = 1 << 11;
    /// `mxDefaultFlag`. (bit 14)
    pub const DEFAULT: u32 = 1 << 14;
    /// `mxFieldFlag`. (bit 15)
    pub const FIELD: u32 = 1 << 15;
    /// `mxFunctionFlag`. (bit 16)
    pub const FUNCTION: u32 = 1 << 16;
    /// `mxDerivedFlag`. (bit 17)
    pub const DERIVED: u32 = 1 << 17;
    /// `mxElisionFlag`. (bit 18)
    pub const ELISION: u32 = 1 << 18;
    /// `mxExpressionNoValue`. (bit 19)
    pub const EXPRESSION_NO_VALUE: u32 = 1 << 19;
    /// `mxForFlag`. (bit 20)
    pub const FOR: u32 = 1 << 20;
    /// `mxGeneratorFlag`. (bit 21)
    pub const GENERATOR: u32 = 1 << 21;
    /// `mxGetterFlag`. (bit 22)
    pub const GETTER: u32 = 1 << 22;
    /// `mxMethodFlag`. (bit 23)
    pub const METHOD: u32 = 1 << 23;
    /// `mxNotSimpleParametersFlag`. (bit 24)
    pub const NOT_SIMPLE_PARAMETERS: u32 = 1 << 24;
    /// `mxSetterFlag`. (bit 25)
    pub const SETTER: u32 = 1 << 25;
    /// `mxShorthandFlag`. (bit 26)
    pub const SHORTHAND: u32 = 1 << 26;
    /// `mxSpreadFlag`. (bit 27)
    pub const SPREAD: u32 = 1 << 27;
    /// `mxStaticFlag`. (bit 28)
    pub const STATIC: u32 = 1 << 28;
    /// `mxYieldFlag`. (bit 30)
    pub const YIELD: u32 = 1 << 30;
    /// `mxYieldingFlag`. (bit 31)
    pub const YIELDING: u32 = 1 << 31;

    /// The subset XS's `fxPushNodeStruct` copies from `parser->flags`
    /// onto every freshly built node (`mxStrictFlag | mxGeneratorFlag |
    /// mxAsyncFlag`).
    pub const INHERITED: u32 = STRICT | GENERATOR | ASYNC;

    /// `mxParserFlags` = `mxCFlag | mxDebugFlag | mxProgramFlag` — the
    /// harness-context bits `fxFunctionExpression`/`fxGeneratorExpression`
    /// carry across into a nested function's fresh `parser->flags`.
    pub const PARSER_FLAGS: u32 = C | (1 << 1) | PROGRAM;
}

/// A leaf value a node can carry in place of (or beside) children — the
/// payload of XS's value-bearing node structs.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// No payload (the common case; all children).
    None,
    /// `txIntegerNode.value`.
    Integer(i32),
    /// `txNumberNode.value`.
    Number(f64),
    /// `txStringNode.value` (cooked), carried as UTF-16 code units — the
    /// same representation the engine (`ironhorse-vm`) settled on at stage 4.
    /// A `String` cannot hold the lone surrogates a JS string literal may
    /// contain (`"\uD800"`), and the coder must emit XS's CESU-8 (an astral
    /// scalar is a 6-byte surrogate pair, a lone surrogate a 3-byte unit),
    /// which is a per-code-unit encoding — so the value is code units end
    /// to end, encoded to CESU-8 only at the coder (`str_to_units` /
    /// `units_to_cesu8`). Boxed, as is a BigInt, so a `Value` is two words
    /// and a [`Node`] fits a 72-byte allocation: every node carries a
    /// `Value`, few a string.
    Str(Box<Vec<u16>>),
    /// `txBigIntNode` — the scanned literal (digits + radix).
    BigInt(Box<crate::lexer::BigIntLiteral>),
}

/// One stack slot / child slot: the four things XS can push.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A real AST node.
    Node(Box<Node>),
    /// A bare symbol (`fxPushSymbol`).
    Symbol(Vec<u16>),
    /// A `NULL` placeholder (`fxPushNULL`).
    Null,
    /// A node list (`fxPushNodeList`), its elements in source order.
    List(Vec<Item>),
}

impl Item {
    /// The expression a run of single-item parentheses wraps: `(eval)` and
    /// `((eval))` are `eval`. A parenthesized expression keeps its Reference
    /// (ES2024 13.2.9.2), so a call through one is a call through the
    /// expression inside. Only parentheses make a one-item `Expressions`
    /// node in an operand position.
    pub fn without_parentheses(&self) -> &Item {
        let mut item = self;
        while let Item::Node(node) = item {
            match (node.token, node.children.first()) {
                (Token::Expressions, Some(Item::List(items))) if items.len() == 1 => {
                    item = &items[0];
                }
                _ => break,
            }
        }
        item
    }
}

/// The deepest tree the compiler will build or walk, in [`Node::depth`]
/// levels.
///
/// Every pass after the parser recurses once per tree level on the host's
/// native stack — the scoper's hoist and bind walks, the coder's node
/// dispatch and symbol interning, the cover-grammar conversions, and the
/// tree's own drop glue — and the tree is deeper than the source is nested
/// wherever the grammar folds a flat run into a left-nested chain:
/// `a + a + … + a` with `n` terms, or `a.b.c…` with `n` members, is `n`
/// levels deep although the parser never recursed for it (a 100,000-term
/// chain, about 200 KB of source, overflowed a 32 MiB stack merely being
/// dropped). [`crate::parser::PARSER_STACK_BUDGET`] bounds source nesting;
/// this bounds the tree itself: the parser refuses to build a node past it
/// with its `"stack overflow"` `SyntaxError`, so no deeper tree ever exists
/// for a later pass to recurse over, and the scoper and coder re-check it
/// as a backstop. It sits above any tree the parser budget can produce
/// through nesting (the deepest, a 512-level statement nest, is about 1,500
/// levels), so only the flat-chain shapes ever reach it.
pub const TREE_DEPTH_LIMIT: u32 = 2048;

/// An AST node: XS's `sxNode` common part (`description->token`, `line`,
/// `flags`) plus its child slots and any leaf payload.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Identity within one parsed tree, preserved by cloning. The parser assigns
    /// monotonically increasing IDs, including to synthesized nodes. Standalone
    /// nodes made by `Node::new` are unassigned (`u32::MAX`); callers assembling
    /// trees by hand must assign distinct IDs before scoping them.
    pub id: u32,
    /// The node kind — `description->token` in XS.
    pub token: Token,
    /// 1-based source line, XS's `node->line`.
    pub line: u32,
    /// The `node->flags` word (see `flags`).
    pub flags: u32,
    /// Child slots, in XS's field order (`children[0]` is the
    /// first-pushed / deepest-on-stack slot). A lone child is held inline.
    pub children: Children,
    /// Leaf payload for value-bearing nodes.
    pub value: Value,
    /// The height of this subtree in node and list levels (a leaf is 1),
    /// maintained by [`Node::new`] so the parser can refuse a tree past
    /// [`TREE_DEPTH_LIMIT`] in constant time per node.
    pub depth: u32,
}

impl Node {
    /// A node of `token` at `line` over `children`, its depth computed from
    /// theirs.
    pub fn new(
        token: Token,
        line: u32,
        flags: u32,
        children: impl Into<Children>,
        value: Value,
    ) -> Node {
        let children = children.into();
        let depth = 1 + children.iter().map(item_depth).max().unwrap_or(0);
        Node {
            id: u32::MAX,
            token,
            line,
            flags,
            children,
            value,
            depth,
        }
    }

    /// A childless node of `token` at `line` with no flags.
    pub fn leaf(token: Token, line: u32) -> Node {
        Node::new(token, line, 0, Children::default(), Value::None)
    }
}

/// A node's child slots: a slice of [`Item`]s, the one-child case held inline.
///
/// Most nodes have exactly one child (a `Block` its `Statements`, a
/// `Statements` its list, a `Statement` its expression), and a `Vec` of one
/// is a second heap block per node: 48 bytes of malloc chunk beside the
/// node's own 96. Holding the lone child in the node halves the allocations
/// of such a tree and cuts about a third of its resident size
/// (`regress-610026.js`'s `{}{}…` evals, two one-child nodes per block,
/// went from about 290 to about 190 bytes per block). The slots read and
/// write as a slice; only a change in their number goes through
/// [`Children::push`], [`Children::pop`] or a conversion from `Vec<Item>`.
#[derive(Clone)]
pub struct Children(ChildSlots);

#[derive(Clone)]
enum ChildSlots {
    Many(Vec<Item>),
    One([Item; 1]),
}

impl Children {
    /// One child, held inline.
    pub fn one(item: Item) -> Children {
        Children(ChildSlots::One([item]))
    }

    /// Append a child slot.
    pub fn push(&mut self, item: Item) {
        match &mut self.0 {
            ChildSlots::Many(items) if !items.is_empty() => items.push(item),
            ChildSlots::Many(_) => self.0 = ChildSlots::One([item]),
            ChildSlots::One(_) => {
                let ChildSlots::One([first]) =
                    std::mem::replace(&mut self.0, ChildSlots::Many(Vec::new()))
                else {
                    unreachable!()
                };
                self.0 = ChildSlots::Many(vec![first, item]);
            }
        }
    }

    /// Remove and return the last child slot.
    pub fn pop(&mut self) -> Option<Item> {
        match &mut self.0 {
            ChildSlots::Many(items) => items.pop(),
            ChildSlots::One(_) => {
                let ChildSlots::One([only]) =
                    std::mem::replace(&mut self.0, ChildSlots::Many(Vec::new()))
                else {
                    unreachable!()
                };
                Some(only)
            }
        }
    }

    /// The child slots as a vector.
    pub fn into_vec(self) -> Vec<Item> {
        match self.0 {
            ChildSlots::Many(items) => items,
            ChildSlots::One([only]) => vec![only],
        }
    }
}

impl Default for Children {
    fn default() -> Children {
        Children(ChildSlots::Many(Vec::new()))
    }
}

impl From<Vec<Item>> for Children {
    fn from(mut items: Vec<Item>) -> Children {
        if items.len() == 1 {
            Children::one(items.pop().expect("one item"))
        } else {
            Children(ChildSlots::Many(items))
        }
    }
}

impl std::ops::Deref for Children {
    type Target = [Item];
    fn deref(&self) -> &[Item] {
        match &self.0 {
            ChildSlots::Many(items) => items,
            ChildSlots::One(one) => one,
        }
    }
}

impl std::ops::DerefMut for Children {
    fn deref_mut(&mut self) -> &mut [Item] {
        match &mut self.0 {
            ChildSlots::Many(items) => items,
            ChildSlots::One(one) => one,
        }
    }
}

impl IntoIterator for Children {
    type Item = Item;
    type IntoIter = std::vec::IntoIter<Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.into_vec().into_iter()
    }
}

impl<'a> IntoIterator for &'a Children {
    type Item = &'a Item;
    type IntoIter = std::slice::Iter<'a, Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl PartialEq for Children {
    fn eq(&self, other: &Children) -> bool {
        **self == **other
    }
}

impl std::fmt::Debug for Children {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

/// The height of one stack/child slot: a node's recorded depth, one more
/// than a list's deepest element, and nothing for a symbol or `NULL`.
pub fn item_depth(item: &Item) -> u32 {
    match item {
        Item::Node(node) => node.depth,
        Item::List(items) => 1 + items.iter().map(item_depth).max().unwrap_or(0),
        Item::Symbol(_) | Item::Null => 0,
    }
}

/// The display name XS gives a node kind (`txNodeDescription.name` in
/// `gxTokenDescriptions`, `xsTree.c`). Used by the fixture dump. Tokens
/// that are never node kinds map to their own debug name; the ones that
/// matter are the node-producing tokens, whose names match XS exactly
/// (including XS's spellings `Exponent`, `PrivateIdenfifier`).
pub fn node_name(token: Token) -> &'static str {
    use Token::*;
    match token {
        Access => "Access",
        Add => "Add",
        AddAssign => "AddAssign",
        And => "And",
        AndAssign => "AndAssign",
        Arg => "Arg",
        Arguments => "Arguments",
        Array => "Array",
        ArrayBinding => "ArrayBinding",
        Assign => "Assign",
        Await => "Await",
        Bigint => "BigInt",
        Binding => "Binding",
        Block => "Block",
        Body => "Body",
        Break => "Break",
        BitAnd => "BitAnd",
        BitAndAssign => "BitAndAssign",
        BitNot => "BitNot",
        BitOr => "BitOr",
        BitOrAssign => "BitOrAssign",
        BitXor => "BitXor",
        BitXorAssign => "BitXorAssign",
        Call => "Call",
        Case => "Case",
        Catch => "Catch",
        Chain => "Chain",
        Class => "Class",
        Coalesce => "Coalesce",
        CoalesceAssign => "CoalesceAssign",
        Const => "Const",
        Continue => "Continue",
        Current => "Current",
        Debugger => "Debugger",
        Decrement => "Decrement",
        Define => "Define",
        Delegate => "Delegate",
        Delete => "Delete",
        Divide => "Divide",
        DivideAssign => "DivideAssign",
        Do => "Do",
        Equal => "Equal",
        Exponentiation => "Exponent",
        ExponentiationAssign => "ExponentAssign",
        Export => "Export",
        Expressions => "Expressions",
        False => "False",
        Field => "Field",
        For => "For",
        ForAwaitOf => "ForAwaitOf",
        ForIn => "ForIn",
        ForOf => "ForOf",
        Function => "Function",
        Generator => "Generator",
        Getter => "Getter",
        Host => "Host",
        If => "If",
        Import => "Import",
        ImportCall => "ImportCall",
        ImportMeta => "ImportMeta",
        In => "In",
        Increment => "Increment",
        Instanceof => "Instanceof",
        Integer => "Integer",
        Items => "Items",
        Label => "Label",
        Let => "Let",
        Member => "Member",
        MemberAt => "MemberAt",
        Minus => "Minus",
        Module => "Module",
        Modulo => "Modulo",
        ModuloAssign => "ModuloAssign",
        More => "More",
        MoreEqual => "MoreEqual",
        Multiply => "Multiply",
        MultiplyAssign => "MultiplyAssign",
        LeftShift => "LeftShift",
        LeftShiftAssign => "LeftShiftAssign",
        Less => "Less",
        LessEqual => "LessEqual",
        New => "New",
        Not => "Not",
        NotEqual => "NotEqual",
        Null => "Null",
        Number => "Number",
        Object => "Object",
        ObjectBinding => "ObjectBinding",
        Option => "Option",
        Or => "Or",
        OrAssign => "OrAssign",
        Params => "Params",
        ParamsBinding => "ParamsBinding",
        Plus => "Plus",
        PrivateIdentifier => "PrivateIdenfifier",
        PrivateMember => "PrivateMember",
        PrivateProperty => "PrivateProperty",
        Program => "Program",
        Property => "Property",
        PropertyAt => "PropertyAt",
        PropertyBinding => "PropertyBinding",
        PropertyBindingAt => "PropertyBindingAt",
        QuestionMark => "QuestionMark",
        Regexp => "Regexp",
        RestBinding => "RestBinding",
        Return => "Return",
        SignedRightShift => "SignedRightShift",
        SignedRightShiftAssign => "SignedRightShiftAssign",
        SkipBinding => "SkipBinding",
        Specifier => "Specifier",
        Spread => "Spread",
        Statement => "Statement",
        Statements => "Statements",
        StrictEqual => "StrictEqual",
        StrictNotEqual => "StrictNotEqual",
        String => "String",
        Subtract => "Subtract",
        SubtractAssign => "SubtractAssign",
        Super => "Super",
        Switch => "Switch",
        Target => "Target",
        Template => "Template",
        TemplateMiddle => "TemplateItem",
        This => "This",
        Throw => "Throw",
        True => "True",
        Try => "Try",
        Typeof => "Typeof",
        Undefined => "Undefined",
        UnsignedRightShift => "UnsignedRightShift",
        UnsignedRightShiftAssign => "UnsignedRightShiftAssign",
        Using => "Using",
        Var => "Var",
        Void => "Void",
        While => "While",
        With => "With",
        Yield => "Yield",
        _ => "?",
    }
}

/// The flag bits worth surfacing in a fixture dump, and their short
/// spellings. Order is deterministic (low bit first).
#[cfg(test)]
const DUMP_FLAGS: &[(u32, &str)] = &[
    (flags::STRICT, "strict"),
    (flags::SUPER, "super"),
    (flags::TARGET, "target"),
    (flags::ARGUMENTS, "arguments"),
    (flags::ARROW, "arrow"),
    (flags::ASYNC, "async"),
    (flags::AWAITING, "awaiting"),
    (flags::BASE, "base"),
    (flags::FIELD, "field"),
    (flags::FUNCTION, "function"),
    (flags::DERIVED, "derived"),
    (flags::ELISION, "elision"),
    (flags::EXPRESSION_NO_VALUE, "novalue"),
    (flags::GENERATOR, "generator"),
    (flags::GETTER, "getter"),
    (flags::METHOD, "method"),
    (flags::SETTER, "setter"),
    (flags::SHORTHAND, "shorthand"),
    (flags::SPREAD, "spread"),
    (flags::STATIC, "static"),
];

/// Render a stack item as a stable, one-line-per-node S-expression, the
/// **dump** side of the crate's dump-and-compare fixture tests. The
/// format is ironhorse's own (it is NOT XS's debug `mxTreePrint`, which is
/// not part of the byte-identity bar); it exists to pin the tree *shape*
/// — node kind, flags, child order — that the coder will later depend
/// on. Deterministic and free of addresses so fixtures are stable.
#[cfg(test)]
pub fn dump(item: &Item) -> String {
    let mut out = String::new();
    dump_item(item, &mut out);
    out
}

#[cfg(test)]
fn dump_item(item: &Item, out: &mut String) {
    match item {
        Item::Null => out.push_str("()"),
        Item::Symbol(s) => {
            out.push_str("#");
            out.push_str(&SymbolName::from_units(s).to_string());
        }
        Item::List(items) => {
            out.push('[');
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                dump_item(it, out);
            }
            out.push(']');
        }
        Item::Node(node) => dump_node(node, out),
    }
}

#[cfg(test)]
fn dump_node(node: &Node, out: &mut String) {
    out.push('(');
    out.push_str(node_name(node.token));
    for (bit, name) in DUMP_FLAGS {
        if node.flags & bit != 0 {
            out.push(' ');
            out.push(':');
            out.push_str(name);
        }
    }
    match &node.value {
        Value::None => {}
        Value::Integer(v) => {
            out.push_str(" ");
            out.push_str(&v.to_string());
        }
        Value::Number(v) => {
            out.push_str(" ");
            out.push_str(&dump_number(*v));
        }
        Value::Str(s) => {
            out.push_str(" ");
            out.push_str(&dump_string(s));
        }
        Value::BigInt(b) => {
            out.push_str(" ");
            out.push_str(&b.digits);
            out.push_str("n/");
            out.push_str(&b.radix.to_string());
        }
    }
    for child in &node.children {
        out.push(' ');
        dump_item(child, out);
    }
    out.push(')');
}

#[cfg(test)]
fn dump_number(v: f64) -> String {
    if v.is_nan() {
        "NaN".to_string()
    } else if v.is_infinite() {
        if v < 0.0 {
            "-Infinity".to_string()
        } else {
            "Infinity".to_string()
        }
    } else if v == v.trunc() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{}", v)
    }
}

/// Encode a Rust `&str` as UTF-16 code units — the AST/coder string
/// representation. Astral scalars become a surrogate pair, mirroring how
/// XS's CESU-8 storage splits them.
pub fn str_to_units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Render UTF-16 code units lossily for diagnostics and directive comparison.
/// Lone surrogates fold to U+FFFD. Property symbols retain their UTF-16
/// units and must never use this diagnostic conversion.
pub fn units_to_string(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

#[cfg(test)]
fn dump_string(units: &[u16]) -> String {
    let s = units_to_string(units);
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Tear a tree down without the recursive drop glue, which took one host
/// frame chain per tree level: a refused 5,000-term `1+1+…` overflowed a
/// 512 KiB wasm stack freeing its partial tree (STACK-DEPTH-REFACTOR.md
/// D1c). Nor does it allocate: a heap worklist would grow in a destructor,
/// where a refusal can only abort.
///
/// The child list being emptied is the worklist. A child that has children
/// of its own (a node's, or a node list's) becomes the next one: its last
/// child moves into the slot the outer worklist's pop just freed, and the
/// outer worklist, as an [`Item::List`], into the slot that move frees,
/// swapped to index 0 so it resumes once the inner one is exhausted. Every
/// push lands in a slot a pop freed, so no buffer grows, and only childless
/// nodes ever drop. `ironhorse-vm/tests/teardown_allocation.rs` drops deep,
/// wide and branching trees on a small stack and requires no allocation.
impl Drop for Node {
    fn drop(&mut self) {
        let mut work = match std::mem::take(&mut self.children).0 {
            ChildSlots::Many(items) if !items.is_empty() => items,
            ChildSlots::Many(_) => return,
            // A run of one-child nodes needs no worklist: each node gives up
            // its child and drops childless, until a node with several
            // children (or a list) supplies the worklist.
            ChildSlots::One([mut item]) => loop {
                match item {
                    Item::Node(mut node) => match std::mem::take(&mut node.children).0 {
                        ChildSlots::One([child]) => item = child,
                        ChildSlots::Many(items) if !items.is_empty() => break items,
                        ChildSlots::Many(_) => return,
                    },
                    Item::List(items) if !items.is_empty() => break items,
                    Item::List(_) | Item::Symbol(_) | Item::Null => return,
                }
            },
        };
        // How many outer worklists are parked, each at index 0 of the next.
        let mut links = 0usize;
        loop {
            if work.len() > usize::from(links > 0) {
                let mut children = match work.pop() {
                    Some(Item::Node(mut node)) => match std::mem::take(&mut node.children).0 {
                        // A lone child takes its parent's slot.
                        ChildSlots::One([child]) => {
                            push_in_place(&mut work, child);
                            continue;
                        }
                        ChildSlots::Many(items) => items,
                    },
                    Some(Item::List(list)) => list,
                    Some(Item::Symbol(_) | Item::Null) => continue,
                    None => break,
                };
                let Some(child) = children.pop() else {
                    continue;
                };
                push_in_place(&mut work, child);
                let outer = std::mem::replace(&mut work, children);
                push_in_place(&mut work, Item::List(outer));
                let top = work.len() - 1;
                work.swap(0, top);
                links += 1;
            } else if links > 0 {
                // Only the link is left: resume the outer worklist.
                match work.pop() {
                    Some(Item::List(outer)) => work = outer,
                    other => {
                        debug_assert!(false, "a parked worklist is a node list: {other:?}");
                        break;
                    }
                }
                links -= 1;
            } else {
                break;
            }
        }
    }
}

/// Push into the slot a pop freed, which never reallocates.
fn push_in_place(list: &mut Vec<Item>, item: Item) {
    debug_assert!(list.len() < list.capacity());
    list.push(item);
}
