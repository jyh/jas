/// Combined lexer, parser, and evaluator for the expression language.
///
/// Public API:
///   evaluate(_:context:)   — evaluate a single expression
///   evaluateText(_:context:) — interpolate {{expr}} in text
///
/// Matches the Rust implementation semantics exactly.

import Foundation

/// Maximum item count returned by `range(...)` (Item 272).
public let exprRangeCap: Int = 1_000_000

// MARK: - Public API

/// Cache of parsed ASTs keyed by source string. ``nil`` cached for
/// unparseable input so we don't reparse known-bad strings.
///
/// Workspace YAML has a finite set of expression strings (~hundreds);
/// the cache reaches steady state after the first render and never
/// grows unboundedly in practice. SwiftUI view-body evaluation runs
/// on the main thread, but the parallel test runner calls `evaluate`
/// from many threads at once, so the dictionary is guarded by
/// `_astCacheLock` — a concurrent read racing a write mutates the
/// dictionary's backing storage mid-lookup and crashes in
/// Dictionary._Variant.lookup.
private var _astCache: [String: Expr?] = [:]
private let _astCacheLock = NSLock()

/// Set JAS_DEBUG_EXPR=1 in the environment to log non-empty
/// expressions that evaluate to `.null`. Parse failures are always
/// logged to stderr (they indicate a real bug).
private func _debugNullExpr() -> Bool {
    ProcessInfo.processInfo.environment["JAS_DEBUG_EXPR"] == "1"
}

/// Evaluate an expression string against a context.
/// Returns `.null` for empty or unparseable input.
func evaluate(_ expr: String, context: [String: Any]) -> Value {
    if expr.isEmpty { return .null }
    let ast: Expr?
    _astCacheLock.lock()
    let cachedEntry = _astCache[expr]
    _astCacheLock.unlock()
    if let cached = cachedEntry {
        ast = cached
    } else {
        ast = parseExpr(expr)
        if ast == nil {
            FileHandle.standardError.write(
                Data("expr parse failed: \(expr)\n".utf8))
        }
        _astCacheLock.lock()
        _astCache[expr] = ast
        _astCacheLock.unlock()
    }
    guard let ast else { return .null }
    let result = evalNode(ast, context)
    if case .null = result, _debugNullExpr() {
        FileHandle.standardError.write(
            Data("expr null result: \(expr)\n".utf8))
    }
    return result
}

/// Evaluate a text string with embedded {{expr}} regions.
/// Returns the string with each {{expr}} replaced by its evaluated
/// value coerced to a string.
func evaluateText(_ text: String, context: [String: Any]) -> String {
    guard text.contains("{{") else { return text }
    var result = ""
    var rest = text[text.startIndex...]
    while let startRange = rest.range(of: "{{") {
        result += rest[rest.startIndex..<startRange.lowerBound]
        let afterOpen = rest[startRange.upperBound...]
        if let endRange = afterOpen.range(of: "}}") {
            let exprStr = String(afterOpen[afterOpen.startIndex..<endRange.lowerBound])
                .trimmingCharacters(in: .whitespaces)
            let val = evaluate(exprStr, context: context)
            result += val.toStringCoerce()
            rest = afterOpen[endRange.upperBound...]
        } else {
            result += String(rest[startRange.lowerBound...])
            return result
        }
    }
    result += rest
    return result
}

// MARK: - Tokens

private enum TokenKind: Equatable {
    case ident(String)
    case number(Double)
    case str(String)
    case color(String)
    case `true`
    case `false`
    case null
    case not
    case and
    case or
    case `in`
    case fun
    case `let`
    case ifKw
    case then
    case elseKw
    case eq       // ==
    case neq      // !=
    case lt       // <
    case gt       // >
    case lte      // <=
    case gte      // >=
    case question
    case colon
    case dot
    case comma
    case lParen
    case rParen
    case lBracket
    case rBracket
    case arrow    // ->
    case larrow   // <-
    case semicolon // ;
    case equals   // =
    case plus     // +
    case minus    // -
    case star     // *
    case slash    // /
    case eof
    case error(String)
}

private struct Token {
    let kind: TokenKind
}

// MARK: - Tokenizer

private func tokenize(_ source: String) -> [Token] {
    var tokens: [Token] = []
    let chars = Array(source)
    let n = chars.count
    var i = 0

    while i < n {
        let c = chars[i]

        // Whitespace (including newlines — YAML > and | folds may
        // embed newlines in expression strings)
        if c == " " || c == "\t" || c == "\n" || c == "\r" {
            i += 1
            continue
        }

        // Color literal: #rrggbb or #rgb
        if c == "#" {
            var j = i + 1
            while j < n && chars[j].isHexDigit {
                j += 1
            }
            let hexLen = j - i - 1
            if hexLen == 3 || hexLen == 6 {
                let s = String(chars[i..<j]).lowercased()
                tokens.append(Token(kind: .color(s)))
                i = j
                continue
            }
            let s = String(chars[i..<j])
            tokens.append(Token(kind: .error(s)))
            i = j
            continue
        }

        // String literal (double or single quotes — matching Python / Rust)
        if c == "\"" || c == "'" {
            let quote = c
            var j = i + 1
            var parts = ""
            while j < n && chars[j] != quote {
                if chars[j] == "\\" && j + 1 < n {
                    parts.append(chars[j + 1])
                    j += 2
                } else {
                    parts.append(chars[j])
                    j += 1
                }
            }
            if j < n { j += 1 }  // consume closing quote
            tokens.append(Token(kind: .str(parts)))
            i = j
            continue
        }

        // Number (digits only — unary minus is handled as an operator)
        if c.isNumber {
            let start = i
            while i < n && chars[i].isNumber { i += 1 }
            if i < n && chars[i] == "." {
                i += 1
                while i < n && chars[i].isNumber { i += 1 }
            }
            let s = String(chars[start..<i])
            tokens.append(Token(kind: .number(Double(s) ?? 0.0)))
            continue
        }

        // Identifier / keyword
        if c.isLetter || c == "_" {
            let start = i
            while i < n && (chars[i].isLetter || chars[i].isNumber || chars[i] == "_") {
                i += 1
            }
            let word = String(chars[start..<i])
            let kind: TokenKind
            switch word {
            case "true": kind = .true
            case "false": kind = .false
            case "null": kind = .null
            case "not": kind = .not
            case "and": kind = .and
            case "or": kind = .or
            case "in": kind = .in
            case "fun": kind = .fun
            case "let": kind = .let
            case "if": kind = .ifKw
            case "then": kind = .then
            case "else": kind = .elseKw
            default: kind = .ident(word)
            }
            tokens.append(Token(kind: kind))
            continue
        }

        // Multi-character operators (order matters)
        if c == "=" && i + 1 < n && chars[i + 1] == "=" {
            tokens.append(Token(kind: .eq)); i += 2; continue
        }
        if c == "!" && i + 1 < n && chars[i + 1] == "=" {
            tokens.append(Token(kind: .neq)); i += 2; continue
        }
        // && and || : C-style synonyms for the 'and'/'or' keywords
        if c == "&" && i + 1 < n && chars[i + 1] == "&" {
            tokens.append(Token(kind: .and)); i += 2; continue
        }
        if c == "|" && i + 1 < n && chars[i + 1] == "|" {
            tokens.append(Token(kind: .or)); i += 2; continue
        }
        // <- : no space between < and - (greedy)
        if c == "<" && i + 1 < n && chars[i + 1] == "-" {
            tokens.append(Token(kind: .larrow)); i += 2; continue
        }
        if c == "<" && i + 1 < n && chars[i + 1] == "=" {
            tokens.append(Token(kind: .lte)); i += 2; continue
        }
        if c == ">" && i + 1 < n && chars[i + 1] == "=" {
            tokens.append(Token(kind: .gte)); i += 2; continue
        }
        // -> : no space between - and > (greedy)
        if c == "-" && i + 1 < n && chars[i + 1] == ">" {
            tokens.append(Token(kind: .arrow)); i += 2; continue
        }

        // Single-character operators
        switch c {
        // Prefix logical NOT — `!=` is handled above, so a bare `!` is `not`.
        case "!": tokens.append(Token(kind: .not))
        case "<": tokens.append(Token(kind: .lt))
        case ">": tokens.append(Token(kind: .gt))
        case "=": tokens.append(Token(kind: .equals))
        case "?": tokens.append(Token(kind: .question))
        case ":": tokens.append(Token(kind: .colon))
        case ".": tokens.append(Token(kind: .dot))
        case ",": tokens.append(Token(kind: .comma))
        case ";": tokens.append(Token(kind: .semicolon))
        case "(": tokens.append(Token(kind: .lParen))
        case ")": tokens.append(Token(kind: .rParen))
        case "[": tokens.append(Token(kind: .lBracket))
        case "]": tokens.append(Token(kind: .rBracket))
        case "+": tokens.append(Token(kind: .plus))
        case "-": tokens.append(Token(kind: .minus))
        case "*": tokens.append(Token(kind: .star))
        case "/": tokens.append(Token(kind: .slash))
        default: tokens.append(Token(kind: .error(String(c))))
        }
        i += 1
    }

    tokens.append(Token(kind: .eof))
    return tokens
}

// MARK: - AST

/// Binary comparison / arithmetic operator.
enum BinOp {
    case eq, neq, lt, gt, lte, gte
    case plus, minus, star, slash
}

/// Literal value kind.
enum LiteralKind {
    case number(Double)
    case str(String)
    case color(String)
    case bool(Bool)
    case null
    case list([Expr])
}

/// Expression AST node.
indirect enum Expr {
    case literal(LiteralKind)
    case path([String])
    case funcCall(name: String, args: [Expr])
    case dotAccess(obj: Expr, member: String)
    case indexAccess(obj: Expr, index: Expr)
    case binaryOp(op: BinOp, left: Expr, right: Expr)
    case unaryNot(Expr)
    case unaryMinus(Expr)
    case ternary(cond: Expr, trueExpr: Expr, falseExpr: Expr)
    case logicalAnd(Expr, Expr)
    case logicalOr(Expr, Expr)
    case lambda(params: [String], body: Expr)
    case letBinding(name: String, value: Expr, body: Expr)
    case assign(target: String, value: Expr)
    case sequence(left: Expr, right: Expr)
}

// MARK: - Parser

private class Parser {
    let tokens: [Token]
    var pos: Int = 0
    /// Set when a required token is missing (a failed `expect`, a malformed
    /// let/assign target). Poisons the whole parse so `parse` returns nil ->
    /// the expression evaluates to null, matching the Python and OCaml
    /// reference parsers which raise on the same input. Without this, a
    /// structurally-broken expression like `if c then t` (no else),
    /// `let x = 5 x`, or `fun x 5` would build a complete AST and evaluate to
    /// a value in Swift/Rust but null in Python/OCaml.
    var error = false

    init(_ tokens: [Token]) {
        self.tokens = tokens
    }

    func peek() -> TokenKind {
        tokens[pos].kind
    }

    @discardableResult
    func advance() -> TokenKind {
        let kind = tokens[pos].kind
        pos += 1
        return kind
    }

    @discardableResult
    func expect(_ expected: TokenKind) -> Bool {
        if discriminant(peek()) == discriminant(expected) {
            pos += 1
            return true
        }
        // A required token is missing -> the input is malformed. Poison the
        // parse so the whole expression rejects to null (see `error`).
        error = true
        return false
    }

    func at(_ kind: TokenKind) -> Bool {
        discriminant(peek()) == discriminant(kind)
    }

    /// Compare token kinds ignoring associated values.
    private func discriminant(_ kind: TokenKind) -> String {
        switch kind {
        case .ident: return "ident"
        case .number: return "number"
        case .str: return "str"
        case .color: return "color"
        case .true: return "true"
        case .false: return "false"
        case .null: return "null"
        case .not: return "not"
        case .and: return "and"
        case .or: return "or"
        case .in: return "in"
        case .fun: return "fun"
        case .let: return "let"
        case .ifKw: return "ifKw"
        case .then: return "then"
        case .elseKw: return "elseKw"
        case .eq: return "eq"
        case .neq: return "neq"
        case .lt: return "lt"
        case .gt: return "gt"
        case .lte: return "lte"
        case .gte: return "gte"
        case .question: return "question"
        case .colon: return "colon"
        case .dot: return "dot"
        case .comma: return "comma"
        case .lParen: return "lParen"
        case .rParen: return "rParen"
        case .lBracket: return "lBracket"
        case .rBracket: return "rBracket"
        case .arrow: return "arrow"
        case .larrow: return "larrow"
        case .semicolon: return "semicolon"
        case .equals: return "equals"
        case .plus: return "plus"
        case .minus: return "minus"
        case .star: return "star"
        case .slash: return "slash"
        case .eof: return "eof"
        case .error: return "error"
        }
    }

    // MARK: - Grammar rules

    func parse() -> Expr? {
        if case .eof = peek() { return nil }
        let node = parseSequence()
        // A poisoned parse (a missing required token: no `else`, no `in`, no
        // `->`, a bad let/assign target) rejects to null, matching Python/OCaml
        // which raise on the same input. Checked before the trailing-token
        // guard because a poisoned parse may have stopped short of EOF.
        if error { return nil }
        // Strict: a complete expression must consume all its tokens. Leftover
        // tokens mean malformed input (an unsupported operator that lexed to
        // error, a stray token, a typo), so reject rather than silently
        // dropping the tail — matching the Rust / OCaml / Python parsers.
        guard case .eof = peek() else { return nil }
        return node
    }

    /// sequence = let_expr (';' let_expr)*
    func parseSequence() -> Expr {
        var node = parseLet()
        while case .semicolon = peek() {
            pos += 1
            let right = parseLet()
            node = .sequence(left: node, right: right)
        }
        return node
    }

    /// let_expr = 'let' IDENT '=' sequence 'in' let_expr | assign
    func parseLet() -> Expr {
        if case .let = peek() {
            pos += 1
            guard case .ident(let name) = peek() else {
                error = true // `let` without an identifier target
                return .literal(.null)
            }
            pos += 1
            expect(.equals)
            let value = parseSequence()
            expect(.in)
            let body = parseLet()
            return .letBinding(name: name, value: value, body: body)
        }
        return parseAssign()
    }

    /// assign = ternary '<-' assign | ternary
    func parseAssign() -> Expr {
        let node = parseTernary()
        if case .larrow = peek() {
            pos += 1
            // The left side must be an identifier (Path with one segment)
            if case .path(let segs) = node, segs.count == 1 {
                let value = parseAssign()
                return .assign(target: segs[0], value: value)
            }
            // Parse error — assignment target must be an identifier
            error = true
            return .literal(.null)
        }
        return node
    }

    /// ternary = 'if' sequence 'then' sequence 'else' sequence | or_expr
    func parseTernary() -> Expr {
        if case .ifKw = peek() {
            pos += 1
            let cond = parseSequence()
            expect(.then)
            let trueExpr = parseSequence()
            expect(.elseKw)
            let falseExpr = parseSequence()
            return .ternary(cond: cond, trueExpr: trueExpr, falseExpr: falseExpr)
        }
        return parseOr()
    }

    /// or_expr = and_expr ( 'or' and_expr )*
    func parseOr() -> Expr {
        var node = parseAnd()
        while case .or = peek() {
            pos += 1
            let right = parseAnd()
            node = .logicalOr(node, right)
        }
        return node
    }

    /// and_expr = not_expr ( 'and' not_expr )*
    func parseAnd() -> Expr {
        var node = parseNot()
        while case .and = peek() {
            pos += 1
            let right = parseNot()
            node = .logicalAnd(node, right)
        }
        return node
    }

    /// not_expr = 'not' not_expr | '-' not_expr | comparison
    func parseNot() -> Expr {
        if case .not = peek() {
            pos += 1
            let operand = parseNot()
            return .unaryNot(operand)
        }
        if case .minus = peek() {
            pos += 1
            let operand = parseNot()
            return .unaryMinus(operand)
        }
        return parseComparison()
    }

    /// comparison = addition ( comp_op addition )?
    func parseComparison() -> Expr {
        let node = parseAddition()
        let op: BinOp?
        switch peek() {
        case .eq: op = .eq
        case .neq: op = .neq
        case .lt: op = .lt
        case .gt: op = .gt
        case .lte: op = .lte
        case .gte: op = .gte
        default: op = nil
        }
        if let op = op {
            pos += 1
            let right = parseAddition()
            return .binaryOp(op: op, left: node, right: right)
        }
        return node
    }

    /// addition = multiplication (('+' | '-') multiplication)*
    func parseAddition() -> Expr {
        var node = parseMultiplication()
        while true {
            if case .plus = peek() {
                pos += 1
                let right = parseMultiplication()
                node = .binaryOp(op: .plus, left: node, right: right)
            } else if case .minus = peek() {
                pos += 1
                let right = parseMultiplication()
                node = .binaryOp(op: .minus, left: node, right: right)
            } else {
                break
            }
        }
        return node
    }

    /// multiplication = primary (('*' | '/') primary)*
    func parseMultiplication() -> Expr {
        var node = parsePrimary()
        while true {
            if case .star = peek() {
                pos += 1
                let right = parsePrimary()
                node = .binaryOp(op: .star, left: node, right: right)
            } else if case .slash = peek() {
                pos += 1
                let right = parsePrimary()
                node = .binaryOp(op: .slash, left: node, right: right)
            } else {
                break
            }
        }
        return node
    }

    /// primary = atom accessor*
    /// accessor = '.' IDENT | '.' NUMBER | '[' expr ']' | '(' args ')'
    func parsePrimary() -> Expr {
        var node = parseAtom()
        while true {
            if case .dot = peek() {
                pos += 1
                switch peek() {
                case .ident(let name):
                    pos += 1
                    node = extendOrDot(node, name)
                case .true:
                    pos += 1
                    node = extendOrDot(node, "true")
                case .false:
                    pos += 1
                    node = extendOrDot(node, "false")
                case .null:
                    pos += 1
                    node = extendOrDot(node, "null")
                case .not:
                    pos += 1
                    node = extendOrDot(node, "not")
                case .and:
                    pos += 1
                    node = extendOrDot(node, "and")
                case .or:
                    pos += 1
                    node = extendOrDot(node, "or")
                case .in:
                    pos += 1
                    node = extendOrDot(node, "in")
                case .fun:
                    pos += 1
                    node = extendOrDot(node, "fun")
                case .let:
                    pos += 1
                    node = extendOrDot(node, "let")
                case .ifKw:
                    pos += 1
                    node = extendOrDot(node, "if")
                case .then:
                    pos += 1
                    node = extendOrDot(node, "then")
                case .elseKw:
                    pos += 1
                    node = extendOrDot(node, "else")
                case .number(let n):
                    // Integer index after dot (e.g. list.0)
                    pos += 1
                    // saturatingInt mirrors Rust's `format!("{}", n as i64)`, so a
                    // huge or non-finite literal after a dot yields the same
                    // segment name in both ports instead of trapping (risk R9).
                    let seg = "\(saturatingInt(n))"
                    node = extendOrDot(node, seg)
                default:
                    break  // unexpected token after dot
                }
            } else if case .lBracket = peek() {
                pos += 1
                let indexExpr = parseSequence()
                expect(.rBracket)
                node = .indexAccess(obj: node, index: indexExpr)
            } else if case .lParen = peek() {
                // Function application: expr(args)
                pos += 1
                var args: [Expr] = []
                if case .rParen = peek() {
                    // no args
                } else {
                    args.append(parseSequence())
                    while case .comma = peek() {
                        pos += 1
                        args.append(parseSequence())
                    }
                }
                expect(.rParen)
                // If node is a Path with one segment, use FuncCall for compat
                if case .path(let segs) = node, segs.count == 1 {
                    node = .funcCall(name: segs[0], args: args)
                } else {
                    node = .funcCall(name: "__apply__", args: [node] + args)
                }
            } else {
                break
            }
        }
        return node
    }

    /// If node is a Path, extend it; otherwise create a DotAccess.
    func extendOrDot(_ node: Expr, _ member: String) -> Expr {
        if case .path(var segs) = node {
            segs.append(member)
            return .path(segs)
        }
        return .dotAccess(obj: node, member: member)
    }

    /// atom = 'fun' ... | IDENT | literal | '(' expr ')' | '[' items ']'
    func parseAtom() -> Expr {
        switch peek() {
        // Lambda: fun x -> body | fun (params) -> body | fun () -> body
        case .fun:
            pos += 1
            var params: [String] = []
            if case .lParen = peek() {
                pos += 1
                if case .rParen = peek() {
                    // nullary
                } else {
                    guard case .ident(let first) = peek() else {
                        return .literal(.null)
                    }
                    pos += 1
                    params.append(first)
                    while case .comma = peek() {
                        pos += 1
                        guard case .ident(let next) = peek() else {
                            return .literal(.null)
                        }
                        pos += 1
                        params.append(next)
                    }
                }
                expect(.rParen)
            } else if case .ident(let name) = peek() {
                // Unary lambda without parens: fun x -> body
                pos += 1
                params.append(name)
            }
            // else: fun -> body is nullary (caught by expect below)
            expect(.arrow)
            let body = parseSequence()
            return .lambda(params: params, body: body)

        case .ident(let name):
            pos += 1
            return .path([name])

        case .number(let n):
            pos += 1
            return .literal(.number(n))

        case .str(let s):
            pos += 1
            return .literal(.str(s))

        case .color(let c):
            pos += 1
            return .literal(.color(c))

        case .true:
            pos += 1
            return .literal(.bool(true))

        case .false:
            pos += 1
            return .literal(.bool(false))

        case .null:
            pos += 1
            return .literal(.null)

        case .lParen:
            pos += 1
            let node = parseSequence()
            expect(.rParen)
            return node

        // List literal: [expr, expr, ...]
        case .lBracket:
            pos += 1
            var items: [Expr] = []
            if case .rBracket = peek() {
                // empty list
            } else {
                items.append(parseSequence())
                while case .comma = peek() {
                    pos += 1
                    items.append(parseSequence())
                }
            }
            expect(.rBracket)
            return .literal(.list(items))

        default:
            // Unexpected token -- return null literal as fallback.
            return .literal(.null)
        }
    }
}

/// Parse an expression string into an AST node. Returns nil for empty input.
private func parseExpr(_ source: String) -> Expr? {
    let tokens = tokenize(source)
    let parser = Parser(tokens)
    return parser.parse()
}

// MARK: - Evaluator

/// Evaluate an AST node against a context.
func evalNode(_ node: Expr, _ ctx: [String: Any]) -> Value {
    switch node {
    case .literal(let lit):
        return evalLiteral(lit, ctx)
    case .path(let segs):
        return evalPath(segs, ctx)
    case .funcCall(let name, let args):
        return evalFunc(name, args, ctx)
    case .dotAccess(let obj, let member):
        return evalDotAccess(obj, member, ctx)
    case .indexAccess(let obj, let index):
        return evalIndexAccess(obj, index, ctx)
    case .binaryOp(let op, let left, let right):
        return evalBinary(op, left, right, ctx)
    case .unaryNot(let operand):
        return evalUnaryNot(operand, ctx)
    case .unaryMinus(let operand):
        return evalUnaryMinus(operand, ctx)
    case .ternary(let cond, let trueExpr, let falseExpr):
        return evalTernary(cond, trueExpr, falseExpr, ctx)
    case .logicalAnd(let left, let right):
        return evalLogicalAnd(left, right, ctx)
    case .logicalOr(let left, let right):
        return evalLogicalOr(left, right, ctx)
    case .lambda(let params, let body):
        return .closure(params: params, body: body, capturedCtx: ctx)
    case .letBinding(let name, let value, let body):
        let val = evalNode(value, ctx)
        var childCtx = ctx
        if case .closure = val {
            childCtx[name] = val
        } else {
            childCtx[name] = val.toAny()
        }
        return evalNode(body, childCtx)
    case .assign(let target, let value):
        let val = evalNode(value, ctx)
        if let storeCb = ctx["__store_cb__"] as? (String, Value) -> Void {
            storeCb(target, val)
        }
        return val
    case .sequence(let left, let right):
        let _ = evalNode(left, ctx)
        return evalNode(right, ctx)
    }
}

// MARK: - Literals

private func evalLiteral(_ lit: LiteralKind, _ ctx: [String: Any]) -> Value {
    switch lit {
    case .number(let n): return .number(n)
    case .str(let s): return .string(s)
    case .color(let c): return Value.colorValue(c)
    case .bool(let b): return .bool(b)
    case .null: return .null
    case .list(let items):
        let values = items.map { evalNode($0, ctx) }
        return .list(values.map { AnyJSON($0.toAny() ?? NSNull()) })
    }
}

// MARK: - Path resolution

private func evalPath(_ segments: [String], _ ctx: [String: Any]) -> Value {
    guard !segments.isEmpty else { return .null }

    let namespace = segments[0]
    guard var obj = ctx[namespace] else { return .null }

    // If the namespace resolves to a Value (e.g. .path or .closure set by
    // foreach/let), handle the typed-value drill cases here.
    if let v = obj as? Value { return typedDrill(v, segments.dropFirst()) }

    for (i, seg) in segments.enumerated().dropFirst() {
        // A typed Value met mid-walk: a behavior param resolved by `toAny()`,
        // which keeps a PATH typed, read back as `param.<name>` (STATUS-jas
        // row 144). It returned null here, so a row drop's `target_parent`
        // reached `move_elements` as nothing.
        if let v = obj as? Value { return typedDrill(v, segments[i...]) }
        if let dict = obj as? [String: Any] {
            guard let next = dict[seg] else { return .null }
            obj = next
        } else if let arr = obj as? [Any] {
            // Try numeric index first
            if let idx = Int(seg), idx >= 0 && idx < arr.count {
                obj = arr[idx]
            } else if seg == "length" {
                return .number(Double(arr.count))
            } else {
                return .null
            }
        } else if let s = obj as? String {
            if seg == "length" {
                return .number(Double(s.count))
            }
            // A String obj may be a serialized-JSON dict put there by
            // Value.toAny() — try deserializing and continuing the drill.
            if let data = s.data(using: .utf8),
               let parsed = try? JSONSerialization.jsonObject(with: data) {
                if let dict = parsed as? [String: Any] {
                    guard let next = dict[seg] else { return .null }
                    obj = next
                    continue
                }
                if let arr = parsed as? [Any] {
                    if let idx = Int(seg), idx >= 0 && idx < arr.count {
                        obj = arr[idx]
                        continue
                    }
                    if seg == "length" {
                        return .number(Double(arr.count))
                    }
                }
            }
            return .null
        } else {
            return .null
        }
    }

    if let v = obj as? Value { return v }
    return Value.fromJson(obj)
}

/// A typed Value reached by a dotted name, and the segments after it: the
/// value itself when none remain, a PATH's member (`depth`, `parent`, `id`,
/// `indices`) when one does, and null otherwise.
private func typedDrill(_ v: Value, _ rest: ArraySlice<String>) -> Value {
    guard let member = rest.first else { return v }
    guard rest.count == 1, case .path(let indices) = v else { return .null }
    switch member {
    case "depth": return .number(Double(indices.count))
    case "parent":
        return indices.isEmpty ? .null : .path(Array(indices.dropLast()))
    case "id": return .string(indices.map { String($0) }.joined(separator: "."))
    case "indices": return .list(indices.map { AnyJSON($0) })
    default: return .null
    }
}

// MARK: - Dot access on computed values

private func evalDotAccess(_ objExpr: Expr, _ member: String, _ ctx: [String: Any]) -> Value {
    let objVal = evalNode(objExpr, ctx)

    // Path computed properties (Phase 3 §6.2)
    if case .path(let indices) = objVal {
        switch member {
        case "depth":
            return .number(Double(indices.count))
        case "parent":
            if indices.isEmpty { return .null }
            return .path(Array(indices.dropLast()))
        case "id":
            return .string(indices.map { String($0) }.joined(separator: "."))
        case "indices":
            return .list(indices.map { AnyJSON($0) })
        default:
            return .null
        }
    }

    // List .length
    if case .list(let arr) = objVal, member == "length" {
        return .number(Double(arr.count))
    }

    // String .length
    if case .string(let s) = objVal, member == "length" {
        return .number(Double(s.count))
    }

    // Dict property access -- Str that is actually serialised JSON object
    if case .string(let s) = objVal {
        if let data = s.data(using: .utf8),
           let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let v = json[member] {
            return Value.fromJson(v)
        }
    }

    // List numeric index via dot (e.g. computed_list.0)
    if case .list(let arr) = objVal {
        if let idx = Int(member), idx >= 0 && idx < arr.count {
            return Value.fromJson(arr[idx].value)
        }
    }

    return .null
}

// MARK: - Index access

private func evalIndexAccess(_ objExpr: Expr, _ indexExpr: Expr, _ ctx: [String: Any]) -> Value {
    let objVal = evalNode(objExpr, ctx)
    let idxVal = evalNode(indexExpr, ctx)
    let key = idxVal.toStringCoerce()

    // Dict-like access via serialised JSON object
    if case .string(let s) = objVal {
        if let data = s.data(using: .utf8),
           let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let v = json[key] {
            return Value.fromJson(v)
        }
    }

    // List numeric index
    if case .list(let arr) = objVal {
        if let idx = Int(key), idx >= 0 && idx < arr.count {
            return Value.fromJson(arr[idx].value)
        }
    }

    return .null
}

// MARK: - Function calls

/// Extract a hex color string from a Value for color functions.
private func colorArg(_ val: Value) -> String {
    switch val {
    case .color(let c): return c
    case .string(let s): return s
    case .null: return "#000000"
    default: return "#000000"
    }
}

/// The `rgb()` builtin's channel conversion — Rust's `val_to_u8` is `*n as u8`.
///
/// The outer clamp of the previous `UInt8(clamping: Int(n))` was fine; the INNER
/// `Int(n)` was the defect, trapping on NaN, ±infinity, and any |n| >= 2^63
/// (e.g. `rgb(10000000000000000000, 0, 0)`) where Rust saturates. Risk R9.
private func valToUInt8(_ v: Value) -> UInt8 {
    if case .number(let n) = v { return saturatingUInt8(n) }
    return 0
}

private func valToDouble(_ v: Value) -> Double {
    if case .number(let n) = v { return n }
    return 0.0
}

/// Keys in ctx that are runtime-context namespaces, not user bindings.
/// When applying a closure, these are refreshed from the caller so state/
/// panel reads are current; captured user bindings stay lexical.
private let namespaceKeys: Set<String> = [
    "state", "panel", "theme", "dialog", "param", "event", "node", "prop",
    "active_document", "workspace", "data"
]

/// Apply a closure value to evaluated arguments (lexical scoping).
private func applyClosure(_ closureVal: Value, _ evaluatedArgs: [Value], _ callerCtx: [String: Any]) -> Value {
    guard case .closure(let params, let body, let capturedCtx) = closureVal else {
        return .null
    }
    guard evaluatedArgs.count == params.count else { return .null }
    // Start from captured (lexical user bindings); refresh only the
    // runtime-context namespaces from the caller so closures see
    // current state/panel values but do NOT pick up caller's user lets.
    var callCtx = capturedCtx
    for k in namespaceKeys {
        if let v = callerCtx[k] {
            callCtx[k] = v
        }
    }
    for (p, a) in zip(params, evaluatedArgs) {
        if case .closure = a {
            callCtx[p] = a
        } else {
            callCtx[p] = a.toAny()
        }
    }
    return evalNode(body, callCtx)
}

/// (dx, dy) held to steps of 45 degrees: the point nearest to it on the nearest
/// of the eight directions. Exactly between two steps the level or the upright
/// one wins. Rust `hold_45`.
func hold45(_ dx: Double, _ dy: Double) -> (Double, Double) {
    let a = abs(dx), b = abs(dy)
    let halfStep = 2.0.squareRoot() - 1  // the tangent of 22.5 degrees
    if b <= a * halfStep { return (dx, 0) }
    if a <= b * halfStep { return (0, dy) }
    let m = (a + b) / 2
    return (dx < 0 ? -m : m, dy < 0 ? -m : m)
}

private func evalFunc(_ name: String, _ args: [Expr], _ ctx: [String: Any]) -> Value {
    // __apply__: first arg is the callee expression result
    if name == "__apply__" && args.count >= 1 {
        let callee = evalNode(args[0], ctx)
        if case .closure = callee {
            let evaluatedArgs = args.dropFirst().map { evalNode($0, ctx) }
            return applyClosure(callee, Array(evaluatedArgs), ctx)
        }
        return .null
    }

    // Check if name resolves to a closure in scope
    if let closureVal = ctx[name] as? Value, case .closure = closureVal {
        let evaluatedArgs = args.map { evalNode($0, ctx) }
        return applyClosure(closureVal, evaluatedArgs, ctx)
    }

    // Color decomposition: single color argument -> number
    typealias DecomposeFunc = (UInt8, UInt8, UInt8) -> Int

    let decompose: DecomposeFunc? = {
        switch name {
        case "hsb_h": return { r, g, b in rgbToHsb(r, g, b).0 }
        case "hsb_s": return { r, g, b in rgbToHsb(r, g, b).1 }
        case "hsb_b": return { r, g, b in rgbToHsb(r, g, b).2 }
        case "rgb_r": return { r, _, _ in Int(r) }
        case "rgb_g": return { _, g, _ in Int(g) }
        case "rgb_b": return { _, _, b in Int(b) }
        case "cmyk_c": return { r, g, b in rgbToCmyk(r, g, b).0 }
        case "cmyk_m": return { r, g, b in rgbToCmyk(r, g, b).1 }
        case "cmyk_y": return { r, g, b in rgbToCmyk(r, g, b).2 }
        case "cmyk_k": return { r, g, b in rgbToCmyk(r, g, b).3 }
        default: return nil
        }
    }()

    if let func_ = decompose {
        guard args.count == 1 else { return .number(0.0) }
        let arg = evalNode(args[0], ctx)
        let c = colorArg(arg)
        let (r, g, b) = parseHex(c)
        return .number(Double(func_(r, g, b)))
    }

    switch name {
    // hex: color -> string (6 hex digits without #)
    case "hex":
        guard args.count == 1 else { return .string("") }
        let arg = evalNode(args[0], ctx)
        let c = colorArg(arg)
        let (r, g, b) = parseHex(c)
        return .string(String(format: "%02x%02x%02x", r, g, b))

    // typed_hex: (text, web_safe) -> color | null (shared typed_hex law, row 692)
    case "typed_hex":
        guard args.count == 2 else { return .null }
        let textVal = evalNode(args[0], ctx)
        let wsVal = evalNode(args[1], ctx)
        let text: String
        switch textVal {
        case .string(let s), .color(let s): text = s
        default: return .null
        }
        guard let (r, g, b) = typedHex(text, webSafe: wsVal.toBool()) else { return .null }
        return Value.colorValue(rgbToHex(r, g, b))

    // trim, lower: one text -> the text without its outer whitespace, or with
    // A to Z made small. A text that reads as a colour ("#abc") is a color from
    // the moment it enters, so it is taken too, and the answer is read again as
    // any text is; anything else, and a wrong arity, is "".
    case "trim", "lower":
        guard args.count == 1 else { return .string("") }
        let text: String
        switch evalNode(args[0], ctx) {
        case .string(let s), .color(let s): text = s
        default: return .string("")
        }
        if name == "trim" { return Value.fromJson(text.whiteSpaceTrimmed()) }
        return Value.fromJson(String(String.UnicodeScalarView(text.unicodeScalars.map { sc in
            (0x41...0x5A).contains(sc.value) ? UnicodeScalar(sc.value + 32)! : sc
        })))

    // rgb: (r, g, b) -> color
    case "rgb":
        guard args.count == 3 else { return .null }
        let vals = args.map { evalNode($0, ctx) }
        let r = valToUInt8(vals[0])
        let g = valToUInt8(vals[1])
        let b = valToUInt8(vals[2])
        return Value.colorValue(rgbToHex(r, g, b))

    // hsb: (h, s, b) -> color
    case "hsb":
        guard args.count == 3 else { return .null }
        let vals = args.map { evalNode($0, ctx) }
        let h = valToDouble(vals[0])
        let s = valToDouble(vals[1])
        let bv = valToDouble(vals[2])
        let (r, g, b) = hsbToRgb(h, s, bv)
        return Value.colorValue(rgbToHex(r, g, b))

    // cmyk: (c, m, y, k) -> color  (each 0-100)
    case "cmyk":
        guard args.count == 4 else { return .null }
        let vals = args.map { evalNode($0, ctx) }
        // Each channel is clamped to its documented 0-100 range BEFORE the
        // arithmetic — see clampChannel for why input-clamping and not
        // output-saturation (risk R9). With the inputs in 0...1 each product is
        // in 0...255, so the conversions below cannot be out of range.
        let c = clampChannel(valToDouble(vals[0]), 0.0, 100.0) / 100.0
        let m = clampChannel(valToDouble(vals[1]), 0.0, 100.0) / 100.0
        let y = clampChannel(valToDouble(vals[2]), 0.0, 100.0) / 100.0
        let k = clampChannel(valToDouble(vals[3]), 0.0, 100.0) / 100.0
        let r = UInt8(((1.0 - c) * (1.0 - k) * 255.0).rounded())
        let g = UInt8(((1.0 - m) * (1.0 - k) * 255.0).rounded())
        let b = UInt8(((1.0 - y) * (1.0 - k) * 255.0).rounded())
        return Value.colorValue(rgbToHex(r, g, b))

    // grayscale: (k) -> color  (k is 0-100, 0=white, 100=black)
    case "grayscale":
        guard args.count == 1 else { return .null }
        let k = clampChannel(valToDouble(evalNode(args[0], ctx)), 0.0, 100.0)
        let v = UInt8(((1.0 - k / 100.0) * 255.0).rounded())
        return Value.colorValue(rgbToHex(v, v, v))

    // invert: color -> color
    case "invert":
        guard args.count == 1 else { return .null }
        let arg = evalNode(args[0], ctx)
        let c = colorArg(arg)
        let (r, g, b) = parseHex(c)
        return Value.colorValue(rgbToHex(255 - r, 255 - g, 255 - b))

    // complement: color -> color (rotate hue 180 degrees)
    case "complement":
        guard args.count == 1 else { return .null }
        let arg = evalNode(args[0], ctx)
        let c = colorArg(arg)
        let (r, g, b) = parseHex(c)
        // The exact form (row 401): each channel becomes max + min - c, which keeps
        // max and min (so S and B, as the spec promises) and turns the hue by 180
        // degrees; a gray (max == min) comes back unchanged. Rounding H, S and B to
        // whole numbers first lost a step (#c86432 gave #3295c7, not #3296c8).
        // max + min <= 510 and each result lies in [min, max], so UInt16 never wraps.
        let sum = UInt16(max(r, g, b)) + UInt16(min(r, g, b))
        return Value.colorValue(rgbToHex(UInt8(sum - UInt16(r)), UInt8(sum - UInt16(g)), UInt8(sum - UInt16(b))))

    // Higher-order functions (Phase 3 §6.1)
    case "any", "all", "map", "filter":
        guard args.count == 2 else {
            return .null
        }
        let lst = evalNode(args[0], ctx)
        let callable = evalNode(args[1], ctx)
        guard case .list(let items) = lst else {
            return .null
        }
        guard case .closure = callable else {
            return .null
        }
        var results: [Value] = []
        for item in items {
            let argVal = Value.fromJson(item.value)
            results.append(applyClosure(callable, [argVal], ctx))
        }
        switch name {
        case "any":
            return .bool(results.contains(where: { $0.toBool() }))
        case "all":
            return .bool(results.allSatisfy({ $0.toBool() }))
        case "map":
            return .list(results.map { r -> AnyJSON in
                switch r {
                case .null: return AnyJSON(NSNull())
                case .bool(let b): return AnyJSON(b)
                case .number(let n): return AnyJSON(n)
                case .string(let s): return AnyJSON(s)
                case .color(let c): return AnyJSON(c)
                case .list(let l): return AnyJSON(l.map { $0.value })
                case .path(let p): return AnyJSON(["__path__": p])
                case .closure: return AnyJSON(NSNull())
                }
            })
        case "filter":
            var kept: [AnyJSON] = []
            for (i, r) in results.enumerated() {
                if r.toBool() { kept.append(items[i]) }
            }
            return .list(kept)
        default:
            return .null
        }

    // Path functions (Phase 3 §6.2)
    case "path":
        var indices: [Int] = []
        for a in args {
            let v = evalNode(a, ctx)
            // The `n >= 0` guard rejects NaN in both ports but ADMITS
            // +infinity, where Rust pushes `n as usize` = usize::MAX and this
            // port trapped (risk R9). The saturated sentinels differ in
            // magnitude because the index types do, but both exceed any
            // container length.
            guard case .number(let n) = v, n >= 0 else { return .null }
            indices.append(saturatingInt(n))
        }
        return .path(indices)

    // A list of child indices, or a path marker, as a PATH value; null for
    // anything else (STATUS-jas item 38 step 3c: an effect writing paths from a
    // row's `node.path`, which is a list). The reference's `as_path`.
    case "as_path":
        guard args.count == 1 else { return .null }
        return indexPath(evalNode(args[0], ctx)).map { .path($0) } ?? .null

    // The rows' paths from one row to another, inclusive, in row order, as path
    // markers; [] when either end is not a row (STATUS-jas item 38 step 3c: a
    // Shift-click on a Layers row). The reference's `tree_row_range`; an end is
    // read as `as_path` reads one. An optional fourth argument is the element
    // tree's full row list: a row in the range marked `collapsed` then brings
    // every row under it from that list, right after it, in its order.
    case "tree_row_range":
        guard args.count == 3 || args.count == 4,
              case .list(let rows) = evalNode(args[0], ctx) else { return .null }
        let pathOf: (AnyJSON) -> [Int]? = { r in
            (r.value as? [String: Any])?["path"].flatMap { indexPath(Value.fromJson($0)) }
        }
        let paths: [[Int]?] = rows.map(pathOf)
        // `args[1...2]` keeps its indices 1 and 2, so read it through an Array.
        let ends = Array(args[1...2]).map { indexPath(evalNode($0, ctx)) }
        guard let from = ends[0], let to = ends[1],
              let a = paths.firstIndex(where: { $0 == from }),
              let b = paths.firstIndex(where: { $0 == to }) else { return .list([]) }
        var every: [[Int]] = []
        if args.count == 4, case .list(let full) = evalNode(args[3], ctx) {
            every = full.compactMap(pathOf)
        }
        var out: [[Int]] = []
        for k in min(a, b)...max(a, b) {
            guard let p = paths[k] else { continue }
            out.append(p)
            if jsonBool((rows[k].value as? [String: Any])?["collapsed"]) == true {
                out += every.filter { $0.count > p.count && Array($0.prefix(p.count)) == p }
            }
        }
        return .list(out.map { AnyJSON(["__path__": $0] as [String: Any]) })

    case "path_child":
        guard args.count == 2 else { return .null }
        let p = evalNode(args[0], ctx)
        let i = evalNode(args[1], ctx)
        // Same guard, same leak as `path` above (risk R9).
        guard case .path(var indices) = p, case .number(let n) = i, n >= 0 else {
            return .null
        }
        indices.append(saturatingInt(n))
        return .path(indices)

    // The Layers reveal (row 78, layers.yaml "When an element is selected on
    // the canvas ..."): `scroll_to_selected`'s value for collapsed_paths. The
    // collapsed entries that are NOT a strict ancestor of a selected path, in
    // stored order and stored form; a selected container itself stays
    // collapsed, and an entry that is not a path is kept. Twin of the
    // reference's and Rust's (`element_tree.json` `reveal_cases`).
    case "tree_reveal":
        guard args.count == 2 else { return .null }
        let vals = args.map { evalNode($0, ctx) }
        guard case .list(let collapsed) = vals[0], case .list(let selection) = vals[1] else { return .null }
        func indexPath(_ v: Any) -> [Int]? {
            let v = (v as? [String: Any]).flatMap { $0.count == 1 ? $0["__path__"] : nil } ?? v
            guard let l = v as? [Any] else { return nil }
            var out: [Int] = []
            for i in l {
                guard let n = i as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID(),
                      n.doubleValue >= 0, n.doubleValue == n.doubleValue.rounded() else { return nil }
                out.append(n.intValue)
            }
            return out
        }
        let selected = selection.compactMap { indexPath($0.value) }
        return .list(collapsed.filter { e in
            guard let c = indexPath(e.value) else { return true }
            return !selected.contains { q in c.count < q.count && Array(q.prefix(c.count)) == c }
        })

    // The Layers tree's rows to draw (STATUS-jas item 38): `layers.yaml`
    // `lp_tree`'s foreach source. Paths arrive as lists or path markers.
    case "tree_visible_rows":
        guard args.count == 4 else { return .null }
        let vals = args.map { evalNode($0, ctx) }
        func jsonPath(_ v: Any) -> [Int]? {
            let raw = (v as? [String: Any])?["__path__"] ?? v
            guard let arr = raw as? [Any] else { return nil }
            let ints = arr.compactMap { jsonInt($0) }
            return ints.count == arr.count ? ints : nil
        }
        func asPath(_ v: Value) -> [Int]? {
            switch v {
            case .path(let p): return p
            case .list(let l):
                let ints = l.compactMap { jsonInt($0.value) }
                return ints.count == l.count ? ints : nil
            default: return nil
            }
        }
        func paths(_ v: Value) -> [[Int]] {
            guard case .list(let l) = v else { return [] }
            return l.compactMap { jsonPath($0.value) }
        }
        guard case .list(let rows) = vals[0] else { return .null }
        let out = treeVisibleRows(rows.compactMap { $0.value as? [String: Any] },
                                  collapsed: paths(vals[1]), panelSelection: paths(vals[2]),
                                  renaming: asPath(vals[3]))
        return .list(out.map { AnyJSON($0) })

    // The rows of `element_tree` at the given paths, IN THE ORDER OF THE
    // PATHS; a path with no row is skipped (row 72(a): `layers.yaml`
    // `lp_breadcrumb`'s foreach source, over `panel.isolation_stack`).
    // Paths arrive as lists or path markers. Twin of the reference's.
    case "tree_rows_at":
        guard args.count == 2 else { return .null }
        let vals = args.map { evalNode($0, ctx) }
        func jsonPath(_ v: Any?) -> [Int]? {
            let raw = (v as? [String: Any])?["__path__"] ?? v
            guard let arr = raw as? [Any] else { return nil }
            let ints = arr.compactMap { jsonInt($0) }
            return ints.count == arr.count ? ints : nil
        }
        guard case .list(let rows) = vals[0] else { return .null }
        var byPath: [[Int]: AnyJSON] = [:]
        for r in rows {
            if let p = jsonPath((r.value as? [String: Any])?["path"]), byPath[p] == nil { byPath[p] = r }
        }
        guard case .list(let ps) = vals[1] else { return .list([]) }
        return .list(ps.compactMap { jsonPath($0.value).flatMap { byPath[$0] } })

    case "path_from_id":
        guard args.count == 1 else { return .null }
        let s = evalNode(args[0], ctx)
        guard case .string(let str) = s else { return .null }
        if str.isEmpty { return .path([]) }
        var parts: [Int] = []
        for p in str.split(separator: ".") {
            if let n = Int(p) { parts.append(n) }
            else { return .null }
        }
        return .path(parts)

    // element_at(path) — resolve against active_document's layer tree
    // (Phase 4). Walks top_level_layers[i0] and descends through
    // .children[i1][i2]... Returns Null for non-path args, empty
    // paths, or out-of-range indices.
    case "element_at":
        guard args.count == 1 else { return .null }
        let p = evalNode(args[0], ctx)
        guard case .path(let indices) = p else { return .null }
        if indices.isEmpty { return .null }
        guard let ad = ctx["active_document"] as? [String: Any],
              let top = ad["top_level_layers"] as? [Any],
              indices[0] >= 0 && indices[0] < top.count
        else { return .null }
        var cur: Any = top[indices[0]]
        for idx in indices.dropFirst() {
            guard let dict = cur as? [String: Any],
                  let kids = dict["children"] as? [Any],
                  idx >= 0 && idx < kids.count
            else { return .null }
            cur = kids[idx]
        }
        return Value.fromJson(cur)

    // reverse: list -> list
    // keys: map -> list of strings, sorted by Unicode code point (no locale
    // collation; the reference's `sorted`). A dict reaches here as its JSON
    // text, the same convention dot access reads (`evalDotAccess`). A non-map
    // gives []. Feeds the Open Brush Library submenu's `items_from`.
    case "keys":
        guard args.count == 1,
              case .string(let s) = evalNode(args[0], ctx),
              let data = s.data(using: .utf8),
              let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else {
            return .list([])
        }
        return .list(obj.keys.sorted { Array($0.unicodeScalars.map(\.value)).lexicographicallyPrecedes(
            $1.unicodeScalars.map(\.value)) }.map { AnyJSON($0) })

    // gradient_reversed / gradient_distributed / gradient_midpoints_reset:
    // stops -> stops, the Gradient panel menu's three transforms
    // (GRADIENT.md §Panel menu; Effects.swift, pinned by
    // test_fixtures/gradient_stop/menu_transform.json). Null when refused.
    case "gradient_reversed", "gradient_distributed", "gradient_midpoints_reset":
        guard args.count == 1 else { return .null }
        guard case .list(let items) = evalNode(args[0], ctx) else { return .null }
        let stops: [Any] = items.map(\.value)
        let out: [[String: Any]]?
        switch name {
        case "gradient_reversed": out = gradientReverseStops(stops)
        case "gradient_distributed": out = gradientDistributeStops(stops)
        default: out = gradientResetMidpoints(stops)
        }
        return out.map { .list($0.map { AnyJSON($0) }) } ?? .null

    case "reverse":
        guard args.count == 1 else { return .null }
        let v = evalNode(args[0], ctx)
        guard case .list(let items) = v else { return .null }
        return .list(items.reversed())

    // anchor_offset_x / anchor_offset_y: (anchor, size) -> number
    // — ARTBOARDS.md §Coordinates and units. Maps a reference-point
    // anchor name to its offset from the artboard's top-left corner.
    case "anchor_offset_x":
        guard args.count == 2 else { return .null }
        let a = evalNode(args[0], ctx)
        let s = evalNode(args[1], ctx)
        guard case .string(let anchor) = a, case .number(let size) = s else { return .null }
        switch anchor {
        case "top_left", "middle_left", "bottom_left":
            return .number(0)
        case "top_center", "center", "bottom_center":
            return .number(size / 2)
        case "top_right", "middle_right", "bottom_right":
            return .number(size)
        default:
            return .number(0)
        }

    case "anchor_offset_y":
        guard args.count == 2 else { return .null }
        let a = evalNode(args[0], ctx)
        let s = evalNode(args[1], ctx)
        guard case .string(let anchor) = a, case .number(let size) = s else { return .null }
        switch anchor {
        case "top_left", "top_center", "top_right":
            return .number(0)
        case "middle_left", "center", "middle_right":
            return .number(size / 2)
        case "bottom_left", "bottom_center", "bottom_right":
            return .number(size)
        default:
            return .number(0)
        }

    // mem: (element, list) -> bool — list membership
    case "mem":
        guard args.count == 2 else { return .bool(false) }
        let elem = evalNode(args[0], ctx)
        let lst = evalNode(args[1], ctx)
        guard case .list(let arr) = lst else { return .bool(false) }
        for item in arr {
            let itemVal = Value.fromJson(item.value)
            if elem.strictEq(itemVal) {
                return .bool(true)
            }
        }
        return .bool(false)

    // ── Math primitives (Phase 3 of Swift YAML tool runtime) ────
    case "min", "max":
        guard !args.isEmpty else { return .null }
        let fold: (Double, Double) -> Double = (name == "min") ? Swift.min : Swift.max
        var acc: Double? = nil
        for a in args {
            let v = evalNode(a, ctx)
            guard case .number(let n) = v else { return .null }
            acc = acc.map { fold($0, n) } ?? n
        }
        return .number(acc ?? 0)

    case "abs":
        guard args.count == 1 else { return .null }
        let a = evalNode(args[0], ctx)
        guard case .number(let n) = a else { return .null }
        return .number(Swift.abs(n))

    case "sqrt":
        guard args.count == 1 else { return .null }
        let a = evalNode(args[0], ctx)
        guard case .number(let n) = a, n >= 0 else { return .null }
        return .number(n.squareRoot())

    case "hypot":
        guard args.count == 2 else { return .null }
        let vx = evalNode(args[0], ctx)
        let vy = evalNode(args[1], ctx)
        guard case .number(let dx) = vx, case .number(let dy) = vy else {
            return .null
        }
        // Foundation's hypot, not `(dx*dx + dy*dy).squareRoot()`: the naive
        // form overflows to +inf and underflows to 0 on the intermediate
        // square. Matches Rust `dx.hypot(dy)` and the reference's
        // `math.hypot` (workspace_interpreter/expr_eval.py).
        return .number(hypot(dx, dy))

    // A way (dx, dy) held to steps of 45 degrees: what Shift does to every line
    // and every move. Each of the two answers one coordinate. Rust `hold_45`.
    case "hold_45_x", "hold_45_y":
        guard args.count == 2 else { return .null }
        let vx = evalNode(args[0], ctx)
        let vy = evalNode(args[1], ctx)
        guard case .number(let dx) = vx, case .number(let dy) = vy else {
            return .null
        }
        let held = hold45(dx, dy)
        return .number(name == "hold_45_x" ? held.0 : held.1)

    // ── Geometry generators (trig in DEGREES, pow, range, fold) ──

    // sin/cos/tan take DEGREES (the app's artist-facing convention).
    case "sin", "cos", "tan":
        guard args.count == 1 else { return .null }
        let a = evalNode(args[0], ctx)
        guard case .number(let n) = a else { return .null }
        let rad = n * (Double.pi / 180)
        switch name {
        case "sin": return .number(sin(rad))
        case "cos": return .number(cos(rad))
        default: return .number(tan(rad))
        }

    // atan2(y, x) -> DEGREES (the inverse of sin/cos; concept fitters use it to
    // recover a placement angle). Args are (y, x), matching libm order.
    case "atan2":
        guard args.count == 2 else { return .null }
        let vy = evalNode(args[0], ctx)
        let vx = evalNode(args[1], ctx)
        guard case .number(let y) = vy, case .number(let x) = vx else {
            return .null
        }
        return .number(atan2(y, x) * (180 / Double.pi))

    // pow(base, exp) -> Number | Null (Null on a non-finite result).
    case "pow":
        guard args.count == 2 else { return .null }
        let vb = evalNode(args[0], ctx)
        let ve = evalNode(args[1], ctx)
        guard case .number(let base) = vb, case .number(let exp) = ve else {
            return .null
        }
        let r = pow(base, exp)
        return r.isFinite ? .number(r) : .null

    // range(start, end) or range(start, end, step); end-exclusive.
    // Caps cardinality at exprRangeCap (1,000,000) and guards float ULP stalls (Item 272).
    case "range":
        guard args.count == 2 || args.count == 3 else { return .null }
        var nums: [Double] = []
        for a in args {
            let v = evalNode(a, ctx)
            guard case .number(let n) = v else { return .null }
            nums.append(n)
        }
        let start = nums[0], end = nums[1]
        let step = nums.count == 3 ? nums[2] : 1.0
        guard start.isFinite && end.isFinite && step.isFinite && step != 0 else { return .null }
        if (step > 0 && start >= end) || (step < 0 && start <= end) {
            return .list([])
        }
        let span = (end - start) / step
        guard span.isFinite && span <= Double(exprRangeCap) else { return .null }
        var out: [AnyJSON] = []
        var n = start
        if step > 0 {
            while n < end {
                if out.count >= exprRangeCap { return .null }
                out.append(AnyJSON(n))
                let nxt = n + step
                if nxt == n { return .null }
                n = nxt
            }
        } else {
            while n > end {
                if out.count >= exprRangeCap { return .null }
                out.append(AnyJSON(n))
                let nxt = n + step
                if nxt == n { return .null }
                n = nxt
            }
        }
        return .list(out)

    // fold(list, init, fn) — left fold; fn is called as fn(acc, item).
    case "fold":
        guard args.count == 3 else { return .null }
        let lst = evalNode(args[0], ctx)
        var acc = evalNode(args[1], ctx)
        let callable = evalNode(args[2], ctx)
        guard case .list(let items) = lst else { return .null }
        guard case .closure = callable else { return .null }
        for item in items {
            let itemVal = Value.fromJson(item.value)
            acc = applyClosure(callable, [acc, itemVal], ctx)
        }
        return acc

    // floor(x) -> Number | Null (rounds toward negative infinity).
    case "floor":
        guard args.count == 1 else { return .null }
        let a = evalNode(args[0], ctx)
        guard case .number(let n) = a else { return .null }
        return .number(n.rounded(.down))

    // mod(a, b) -> floored modulo a - b*floor(a/b) (sign of b); Null on b == 0.
    // Defined explicitly so every interpreter agrees regardless of its native
    // remainder operator's sign convention.
    case "mod":
        guard args.count == 2 else { return .null }
        let va = evalNode(args[0], ctx)
        let vb = evalNode(args[1], ctx)
        guard case .number(let a) = va, case .number(let b) = vb, b != 0 else {
            return .null
        }
        return .number(a - b * (a / b).rounded(.down))

    // brush_type_of(slug) — look up a brush in brush_libraries by
    // "lib_id/brush_slug" and return its `type` field as a string.
    // Returns .null if the slug doesn't resolve. Consumed by
    // BLOB_BRUSH_TOOL.md §Runtime tip resolution to gate the
    // dialog's Size/Angle/Roundness rows on the active brush being
    // Calligraphic.
    case "brush_type_of":
        guard args.count == 1 else { return .null }
        guard case .string(let slug) = evalNode(args[0], ctx) else {
            return .null
        }
        guard let slashIdx = slug.firstIndex(of: "/") else { return .null }
        let libId = String(slug[..<slashIdx])
        let brushSlug = String(slug[slug.index(after: slashIdx)...])
        guard let libs = ctx["brush_libraries"] as? [String: Any],
              let lib = libs[libId] as? [String: Any],
              let brushes = lib["brushes"] as? [[String: Any]] else {
            return .null
        }
        for b in brushes {
            if (b["slug"] as? String) == brushSlug {
                if let t = b["type"] as? String {
                    return .string(t)
                }
                return .null
            }
        }
        return .null

    // ── Document-aware primitives (Phase 3) ─────────────────────
    //
    // Available only during a tool dispatch that has registered a
    // Document via registerDocument(). Outside dispatch they degrade
    // to .null / .bool(false).

    // hit_test(x, y[, root]) — the third argument, the isolation root (G11,
    // STATUS-jas row 73), scopes the scan to that container's children. null
    // (or an empty path) is the plain scan; a non-path reads as null.
    case "hit_test":
        guard args.count == 2 || args.count == 3 else { return .null }
        let vx = evalNode(args[0], ctx)
        let vy = evalNode(args[1], ctx)
        guard case .number(let x) = vx, case .number(let y) = vy else {
            return .null
        }
        var root: [Int] = []
        if args.count == 3 {
            let vr = evalNode(args[2], ctx)
            if vr != .null {
                guard let p = indexPath(vr) else { return .null }
                root = p
            }
        }
        return root.isEmpty ? docHitTest(x, y) : docHitTest(x, y, root: root)

    case "hit_test_deep":
        guard args.count == 2 || args.count == 3 else { return .null }
        let vx = evalNode(args[0], ctx)
        let vy = evalNode(args[1], ctx)
        guard case .number(let x) = vx, case .number(let y) = vy else {
            return .null
        }
        var includeLocked = false
        if args.count == 3 {
            switch evalNode(args[2], ctx) {
            case .bool(let b): includeLocked = b
            case .null: includeLocked = false
            default: return .null
            }
        }
        return docHitTestDeep(x, y, includeLocked: includeLocked)

    // is_group(path) — true iff the registered document resolves the path to
    // a Group (G11). False for a non-path, no document, or no such element.
    case "is_group":
        guard args.count == 1, case .path(let p) = evalNode(args[0], ctx) else { return .bool(false) }
        return docIsGroup(p)

    case "selection_contains":
        guard args.count == 1 else { return .bool(false) }
        let v = evalNode(args[0], ctx)
        guard case .path(let p) = v else { return .bool(false) }
        return docSelectionContains(p)

    case "selection_empty":
        return docSelectionEmpty()

    // ── Buffer primitives (Phase 3) ─────────────────────────────

    case "buffer_length":
        guard args.count == 1 else { return .number(0) }
        let v = evalNode(args[0], ctx)
        guard case .string(let name) = v else { return .number(0) }
        return .number(Double(pointBuffersLength(name)))

    case "anchor_buffer_length":
        guard args.count == 1 else { return .number(0) }
        let v = evalNode(args[0], ctx)
        guard case .string(let name) = v else { return .number(0) }
        return .number(Double(anchorBuffersLength(name)))

    case "anchor_buffer_hit":
        // Whether a handle or an anchor of the buffer lies within r of
        // (x, y): what a press of the Pen takes hold of.
        guard args.count == 4,
              case .string(let name) = evalNode(args[0], ctx),
              case .number(let x) = evalNode(args[1], ctx),
              case .number(let y) = evalNode(args[2], ctx),
              case .number(let r) = evalNode(args[3], ctx) else { return .bool(false) }
        return .bool(anchorBuffersHit(name, x, y, r) != nil)

    case "anchor_buffer_close_hit":
        guard args.count == 4 else { return .bool(false) }
        let vn = evalNode(args[0], ctx)
        let vx = evalNode(args[1], ctx)
        let vy = evalNode(args[2], ctx)
        let vr = evalNode(args[3], ctx)
        guard case .string(let name) = vn,
              case .number(let x) = vx,
              case .number(let y) = vy,
              case .number(let r) = vr else {
            return .bool(false)
        }
        if anchorBuffersLength(name) < 2 { return .bool(false) }
        guard let first = anchorBuffersFirst(name) else { return .bool(false) }
        let dx = x - first.x
        let dy = y - first.y
        // hypot, not the naive squares — see the `hypot` case above.
        return .bool(hypot(dx, dy) <= r)

    // Unknown function
    default:
        return .null
    }
}

// MARK: - Binary operators

private func evalBinary(_ op: BinOp, _ left: Expr, _ right: Expr, _ ctx: [String: Any]) -> Value {
    let lv = evalNode(left, ctx)
    let rv = evalNode(right, ctx)

    switch op {
    case .eq: return .bool(lv.strictEq(rv))
    case .neq: return .bool(!lv.strictEq(rv))
    case .lt: return numericCmp(lv, rv) { $0 < $1 }
    case .gt: return numericCmp(lv, rv) { $0 > $1 }
    case .lte: return numericCmp(lv, rv) { $0 <= $1 }
    case .gte: return numericCmp(lv, rv) { $0 >= $1 }
    case .plus:
        if case .number(let a) = lv, case .number(let b) = rv {
            return .number(a + b)
        }
        // String concatenation
        return .string(lv.toStringCoerce() + rv.toStringCoerce())
    case .minus:
        if case .number(let a) = lv, case .number(let b) = rv {
            return .number(a - b)
        }
        return .null
    case .star:
        if case .number(let a) = lv, case .number(let b) = rv {
            return .number(a * b)
        }
        return .null
    case .slash:
        if case .number(let a) = lv, case .number(let b) = rv {
            if b == 0 { return .null }
            return .number(a / b)
        }
        return .null
    }
}

private func numericCmp(_ left: Value, _ right: Value, _ f: (Double, Double) -> Bool) -> Value {
    if case .number(let a) = left, case .number(let b) = right {
        return .bool(f(a, b))
    }
    return .bool(false)
}

// MARK: - Unary not

private func evalUnaryNot(_ operand: Expr, _ ctx: [String: Any]) -> Value {
    let val = evalNode(operand, ctx)
    return .bool(!val.toBool())
}

// MARK: - Unary minus

private func evalUnaryMinus(_ operand: Expr, _ ctx: [String: Any]) -> Value {
    let val = evalNode(operand, ctx)
    if case .number(let n) = val {
        return .number(-n)
    }
    return .null
}

// MARK: - Ternary

private func evalTernary(_ cond: Expr, _ trueExpr: Expr, _ falseExpr: Expr, _ ctx: [String: Any]) -> Value {
    let condVal = evalNode(cond, ctx)
    if condVal.toBool() {
        return evalNode(trueExpr, ctx)
    } else {
        return evalNode(falseExpr, ctx)
    }
}

// MARK: - Logical operators (short-circuit)

private func evalLogicalAnd(_ left: Expr, _ right: Expr, _ ctx: [String: Any]) -> Value {
    let lv = evalNode(left, ctx)
    if !lv.toBool() { return lv }
    return evalNode(right, ctx)
}

private func evalLogicalOr(_ left: Expr, _ right: Expr, _ ctx: [String: Any]) -> Value {
    let lv = evalNode(left, ctx)
    if lv.toBool() { return lv }
    return evalNode(right, ctx)
}

/// A PATH value, a list of non-negative integer indices, or a path marker
/// (which `Value.fromJson` already reads as a PATH) as indices; nil for
/// anything else. `as_path` and `tree_row_range` read their paths through it.
private func indexPath(_ v: Value) -> [Int]? {
    switch v {
    case .path(let p): return p
    case .list(let items):
        var out: [Int] = []
        for item in items {
            // A JSON bool bridges to an NSNumber too: the CF type tells them apart.
            guard let num = item.value as? NSNumber, CFGetTypeID(num) != CFBooleanGetTypeID(),
                  num.doubleValue >= 0, let i = intIfIntegral(num.doubleValue) else { return nil }
            out.append(i)
        }
        return out
    default: return nil
    }
}
