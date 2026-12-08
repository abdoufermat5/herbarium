// Offline React / JSX / TSX artifact compiler and self-contained runtime.
// Converts React/JSX/TSX source into a standalone HTML document that passes
// Herbarium's strict offline CSP (`script-src 'self' 'unsafe-inline';
// connect-src 'none';`): zero eval, zero `new Function`, zero network fetches.

use crate::markdown::escape_html;

/// Render a React/JSX/TSX artifact as a complete, self-contained offline HTML page.
pub fn react_page(source: &str, title: &str) -> String {
    let title = title.trim();
    let title = if title.is_empty() {
        "React Artifact"
    } else {
        title
    };
    let escaped_title = escape_html(title);

    let transpiled = escape_script_close(&transpile_react(source));

    let mut out =
        String::with_capacity(transpiled.len() + REACT_CSS.len() + REACT_RUNTIME.len() + 1024);
    out.push_str("<!doctype html>\n<html>\n<head>\n");
    out.push_str("<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str("<meta name=\"color-scheme\" content=\"light dark\">\n");
    out.push_str("<title>");
    out.push_str(&escaped_title);
    out.push_str("</title>\n");
    out.push_str("<style>\n");
    out.push_str(REACT_CSS);
    out.push_str("\n</style>\n");
    out.push_str("</head>\n<body>\n");
    out.push_str("<div id=\"root\"></div>\n");
    out.push_str("<script>\n");
    out.push_str(REACT_RUNTIME);
    out.push_str("\n</script>\n");
    out.push_str("<script>\n(function(){\n\"use strict\";\n");
    out.push_str("var __h = window.__HerbariumReact.createElement;\n");
    out.push_str("var __Fragment = window.__HerbariumReact.Fragment;\n");
    out.push_str("try {\n");
    out.push_str(&transpiled);
    out.push_str("\nvar __entry = (typeof __HerbariumDefaultExport !== \"undefined\" && __HerbariumDefaultExport)");
    out.push_str(" || (typeof App !== \"undefined\" && App)");
    out.push_str(" || (typeof Component !== \"undefined\" && Component)");
    out.push_str(" || (typeof Main !== \"undefined\" && Main)");
    out.push_str(" || null;\n");
    out.push_str("var __rootEl = document.getElementById(\"root\");\n");
    out.push_str("if (__entry) {\n");
    out.push_str("  window.__HerbariumMount(__entry, __rootEl);\n");
    out.push_str("} else {\n");
    out.push_str("  window.__HerbariumRenderError(__rootEl, \"No default React component export found.\");\n");
    out.push_str("}\n");
    out.push_str("} catch (err) {\n");
    out.push_str("  window.__HerbariumRenderError(document.getElementById(\"root\"), err);\n");
    out.push_str("}\n})();\n</script>\n</body>\n</html>");
    out
}

/// Transpile React/JSX/TSX module source into plain browser-runnable JavaScript
/// backed by `__h`, `__Fragment`, `window.__HerbariumReact`,
/// `window.__HerbariumLucide`, and `window.__HerbariumStub`.
pub(crate) fn transpile_react(source: &str) -> String {
    let stage1 = transpile_jsx(source);
    let stage2 = rewrite_modules_and_ts(&stage1);
    strip_post_jsx_ts(&stage2)
}

/// Prevent embedded JS from terminating the enclosing `<script>` element.
pub(crate) fn escape_script_close(js: &str) -> String {
    let bytes = js.as_bytes();
    let mut out = String::with_capacity(js.len());
    let mut i = 0;
    let mut copied = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if i + 8 <= bytes.len() && js[i..i + 8].eq_ignore_ascii_case("</script") {
                out.push_str(&js[copied..i]);
                out.push_str("<\\/");
                out.push_str(&js[i + 2..i + 8]);
                i += 8;
                copied = i;
                continue;
            }
            if i + 4 <= bytes.len() && &bytes[i..i + 4] == b"<!--" {
                out.push_str(&js[copied..i]);
                out.push_str("<\\!--");
                i += 4;
                copied = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&js[copied..]);
    out
}

/* ---------------------------------------------------------------- Scanner */

struct Scanner<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Scanner<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn peek_byte(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.src.as_bytes().get(self.pos + offset).copied()
    }

    fn starts_with(&self, pat: &str) -> bool {
        self.rest().starts_with(pat)
    }

    fn advance_char(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn advance_bytes(&mut self, n: usize) {
        self.pos = (self.pos + n).min(self.src.len());
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            self.skip_ws();
            if self.starts_with("//") {
                self.skip_line_comment();
            } else if self.starts_with("/*") {
                self.skip_block_comment();
            } else {
                break;
            }
        }
    }

    fn skip_line_comment(&mut self) -> &'a str {
        let start = self.pos;
        while let Some(b) = self.peek_byte() {
            self.pos += 1;
            if b == b'\n' {
                break;
            }
        }
        &self.src[start..self.pos]
    }

    fn skip_block_comment(&mut self) -> &'a str {
        let start = self.pos;
        self.advance_bytes(2);
        while !self.eof() {
            if self.starts_with("*/") {
                self.advance_bytes(2);
                break;
            }
            self.advance_char();
        }
        &self.src[start..self.pos]
    }

    fn skip_string(&mut self) -> &'a str {
        let start = self.pos;
        let quote = match self.peek_byte() {
            Some(q @ (b'\'' | b'"')) => q,
            _ => return "",
        };
        self.pos += 1;
        while !self.eof() {
            match self.peek_byte() {
                Some(b'\\') => {
                    self.pos += 1;
                    self.advance_char();
                }
                Some(b) if b == quote => {
                    self.pos += 1;
                    break;
                }
                Some(b'\n') => break,
                _ => {
                    self.advance_char();
                }
            }
        }
        &self.src[start..self.pos]
    }

    fn skip_template_raw(&mut self) -> &'a str {
        let start = self.pos;
        if self.peek_byte() != Some(b'`') {
            return "";
        }
        self.pos += 1;
        while !self.eof() {
            match self.peek_byte() {
                Some(b'\\') => {
                    self.pos += 1;
                    self.advance_char();
                }
                Some(b'`') => {
                    self.pos += 1;
                    break;
                }
                Some(b'$') if self.peek_at(1) == Some(b'{') => {
                    self.pos += 2;
                    let mut depth = 1usize;
                    while !self.eof() && depth > 0 {
                        match self.peek_byte() {
                            Some(b'\'' | b'"') => {
                                self.skip_string();
                            }
                            Some(b'`') => {
                                self.skip_template_raw();
                            }
                            Some(b'/') if self.peek_at(1) == Some(b'/') => {
                                self.skip_line_comment();
                            }
                            Some(b'/') if self.peek_at(1) == Some(b'*') => {
                                self.skip_block_comment();
                            }
                            Some(b'{') => {
                                depth += 1;
                                self.pos += 1;
                            }
                            Some(b'}') => {
                                depth -= 1;
                                self.pos += 1;
                            }
                            _ => {
                                self.advance_char();
                            }
                        }
                    }
                }
                _ => {
                    self.advance_char();
                }
            }
        }
        &self.src[start..self.pos]
    }

    fn skip_regex(&mut self) -> &'a str {
        let start = self.pos;
        if self.peek_byte() != Some(b'/') {
            return "";
        }
        self.pos += 1;
        let mut in_class = false;
        while !self.eof() {
            match self.peek_byte() {
                Some(b'\\') => {
                    self.pos += 1;
                    self.advance_char();
                }
                Some(b'[') => {
                    in_class = true;
                    self.pos += 1;
                }
                Some(b']') => {
                    in_class = false;
                    self.pos += 1;
                }
                Some(b'/') if !in_class => {
                    self.pos += 1;
                    while let Some(b) = self.peek_byte() {
                        if b.is_ascii_alphabetic() {
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    break;
                }
                Some(b'\n') => break,
                _ => {
                    self.advance_char();
                }
            }
        }
        &self.src[start..self.pos]
    }

    fn read_ident(&mut self) -> &'a str {
        let start = self.pos;
        if let Some(ch) = self.peek()
            && is_ident_start(ch)
        {
            self.pos += ch.len_utf8();
            while let Some(c) = self.peek() {
                if is_ident_continue(c) {
                    self.pos += c.len_utf8();
                } else {
                    break;
                }
            }
        }
        &self.src[start..self.pos]
    }

    fn skip_balanced(&mut self, open: u8, close: u8) -> &'a str {
        let start = self.pos;
        if self.peek_byte() != Some(open) {
            return "";
        }
        self.pos += 1;
        let mut depth = 1usize;
        while !self.eof() && depth > 0 {
            match self.peek_byte() {
                Some(b'\'' | b'"') => {
                    self.skip_string();
                }
                Some(b'`') => {
                    self.skip_template_raw();
                }
                Some(b'/') if self.peek_at(1) == Some(b'/') => {
                    self.skip_line_comment();
                }
                Some(b'/') if self.peek_at(1) == Some(b'*') => {
                    self.skip_block_comment();
                }
                Some(b) if b == open => {
                    depth += 1;
                    self.pos += 1;
                }
                Some(b) if b == close => {
                    depth -= 1;
                    self.pos += 1;
                }
                _ => {
                    self.advance_char();
                }
            }
        }
        &self.src[start..self.pos]
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$'
}

fn is_ident_continue(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

fn is_expr_keyword(word: &str) -> bool {
    matches!(
        word,
        "return"
            | "case"
            | "default"
            | "throw"
            | "yield"
            | "await"
            | "typeof"
            | "void"
            | "delete"
            | "in"
            | "instanceof"
            | "of"
            | "new"
            | "else"
            | "do"
    )
}

fn js_string_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/* --------------------------- Stage 1: Modules & TypeScript Declarations */

fn rewrite_modules_and_ts(source: &str) -> String {
    let mut sc = Scanner::new(source);
    let mut out = String::with_capacity(source.len() + 128);
    let mut default_export_name: Option<String> = None;
    let mut at_stmt_start = true;
    let mut expr_allowed = true;

    while !sc.eof() {
        let Some(b) = sc.peek_byte() else { break };

        if b == b'\'' || b == b'"' {
            out.push_str(sc.skip_string());
            at_stmt_start = false;
            expr_allowed = false;
            continue;
        }
        if b == b'`' {
            out.push_str(sc.skip_template_raw());
            at_stmt_start = false;
            expr_allowed = false;
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'/') {
            out.push_str(sc.skip_line_comment());
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'*') {
            out.push_str(sc.skip_block_comment());
            continue;
        }
        if b == b'/' && expr_allowed {
            out.push_str(sc.skip_regex());
            at_stmt_start = false;
            expr_allowed = false;
            continue;
        }

        if b.is_ascii_whitespace() {
            if b == b'\n' {
                at_stmt_start = true;
            }
            out.push(b as char);
            sc.pos += 1;
            continue;
        }

        // Arrow function parameter lists with TS types: `(a: number, b?: string): void =>`
        if b == b'(' {
            if let Some((cleaned, new_pos)) = try_clean_arrow_params(source, sc.pos) {
                out.push_str(&cleaned);
                sc.pos = new_pos;
                at_stmt_start = false;
                expr_allowed = true;
                continue;
            }
            out.push('(');
            sc.pos += 1;
            at_stmt_start = false;
            expr_allowed = true;
            continue;
        }

        if is_ident_start(sc.peek().unwrap_or('\0')) {
            let ident = sc.read_ident();

            if at_stmt_start && ident == "import" && looks_like_import_stmt(source, sc.pos) {
                let rewritten = consume_import_stmt(&mut sc);
                out.push_str(&rewritten);
                at_stmt_start = true;
                expr_allowed = true;
                continue;
            }

            if at_stmt_start && ident == "export" && looks_like_export_stmt(source, sc.pos) {
                let rewritten = consume_export_stmt(&mut sc, &mut default_export_name);
                out.push_str(&rewritten);
                at_stmt_start = false;
                expr_allowed = true;
                continue;
            }

            if at_stmt_start && ident == "interface" && looks_like_ts_interface(source, sc.pos) {
                skip_ts_interface(&mut sc);
                at_stmt_start = true;
                expr_allowed = true;
                continue;
            }

            if at_stmt_start && ident == "type" && looks_like_ts_type_alias(source, sc.pos) {
                skip_ts_type_alias(&mut sc);
                at_stmt_start = true;
                expr_allowed = true;
                continue;
            }

            if ident == "function" {
                let fn_sig = consume_function_header(&mut sc);
                out.push_str("function");
                out.push_str(&fn_sig);
                at_stmt_start = false;
                expr_allowed = true;
                continue;
            }

            if matches!(ident, "const" | "let" | "var")
                && sc.peek_byte().is_some_and(|c| c.is_ascii_whitespace())
            {
                out.push_str(ident);
                let decl = consume_var_binding_type(&mut sc);
                out.push_str(&decl);
                at_stmt_start = false;
                expr_allowed = true;
                continue;
            }

            // Generic call arguments like `useState<number[]>(...)` or `useRef<HTMLDivElement | null>(null)`
            out.push_str(ident);
            if !is_expr_keyword(ident)
                && !matches!(
                    ident,
                    "if" | "while" | "for" | "switch" | "catch" | "return"
                )
                && sc.peek_byte() == Some(b'<')
                && let Some(after_generic) = try_skip_call_generic(source, sc.pos)
            {
                sc.pos = after_generic;
            }
            at_stmt_start = false;
            expr_allowed = is_expr_keyword(ident);
            continue;
        }

        // Punctuators
        match b {
            b';' | b'{' | b'}' => {
                out.push(b as char);
                sc.pos += 1;
                at_stmt_start = true;
                expr_allowed = true;
            }
            b')' | b']' => {
                out.push(b as char);
                sc.pos += 1;
                at_stmt_start = false;
                expr_allowed = false;
            }
            b'=' if sc.peek_at(1) == Some(b'>') => {
                out.push_str("=>");
                sc.pos += 2;
                at_stmt_start = false;
                expr_allowed = true;
            }
            b'+' if sc.peek_at(1) == Some(b'+') => {
                out.push_str("++");
                sc.pos += 2;
                at_stmt_start = false;
                expr_allowed = false;
            }
            b'-' if sc.peek_at(1) == Some(b'-') => {
                out.push_str("--");
                sc.pos += 2;
                at_stmt_start = false;
                expr_allowed = false;
            }
            b',' | b':' | b'?' | b'=' | b'!' | b'~' | b'+' | b'-' | b'*' | b'/' | b'%' | b'&'
            | b'|' | b'^' | b'<' | b'>' => {
                out.push(b as char);
                sc.pos += 1;
                at_stmt_start = false;
                expr_allowed = true;
            }
            _ => {
                if let Some(ch) = sc.advance_char() {
                    out.push(ch);
                }
                at_stmt_start = false;
                expr_allowed = false;
            }
        }
    }

    if let Some(name) = default_export_name {
        out.push_str("\nvar __HerbariumDefaultExport = ");
        out.push_str(&name);
        out.push_str(";\n");
    }

    out
}

fn looks_like_import_stmt(src: &str, pos: usize) -> bool {
    let mut sc = Scanner { src, pos };
    sc.skip_ws();
    matches!(sc.peek_byte(), Some(b'{' | b'*' | b'\'' | b'"'))
        || sc.peek().is_some_and(is_ident_start)
}

fn looks_like_export_stmt(src: &str, pos: usize) -> bool {
    let mut sc = Scanner { src, pos };
    sc.skip_ws();
    matches!(sc.peek_byte(), Some(b'{' | b'*')) || sc.peek().is_some_and(is_ident_start)
}

fn consume_import_stmt(sc: &mut Scanner<'_>) -> String {
    sc.skip_ws();
    // Side-effect import: `import "./foo.css";`
    if matches!(sc.peek_byte(), Some(b'\'' | b'"')) {
        let _spec = sc.skip_string();
        sc.skip_ws();
        if sc.peek_byte() == Some(b';') {
            sc.pos += 1;
        }
        return String::new();
    }

    // Collect clause until `from` keyword (respecting `{ ... }`).
    let clause_start = sc.pos;
    let mut clause_end = sc.pos;
    let mut found_from = false;

    while !sc.eof() {
        sc.skip_ws_and_comments();
        if sc.peek_byte() == Some(b'{') {
            sc.skip_balanced(b'{', b'}');
            clause_end = sc.pos;
            continue;
        }
        if sc.starts_with("from") {
            let next = sc.peek_at(4);
            if next.is_none_or(|c| c.is_ascii_whitespace() || c == b'\'' || c == b'"') {
                sc.advance_bytes(4);
                found_from = true;
                break;
            }
        }
        if matches!(sc.peek_byte(), Some(b';' | b'\n')) && !sc.rest().contains("from") {
            break;
        }
        if sc.peek_byte() == Some(b';') {
            sc.pos += 1;
            break;
        }
        sc.advance_char();
        clause_end = sc.pos;
    }

    if !found_from {
        return String::new();
    }

    sc.skip_ws_and_comments();
    let raw_spec = sc.skip_string();
    let spec = raw_spec
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| {
            raw_spec
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
        })
        .unwrap_or(raw_spec);
    sc.skip_ws();
    if sc.peek_byte() == Some(b';') {
        sc.pos += 1;
    }

    let clause = sc.src[clause_start..clause_end].trim();
    if clause.starts_with("type ")
        || clause.starts_with("type{")
        || clause.starts_with("type\t")
        || clause.starts_with("type\n")
    {
        return String::new();
    }

    let target = match spec {
        "react" | "react-dom" | "react-dom/client" => "window.__HerbariumReact".to_string(),
        "lucide-react" => "window.__HerbariumLucide".to_string(),
        other => format!("window.__HerbariumStub({})", js_string_literal(other)),
    };

    rewrite_import_clause(clause, &target)
}

fn rewrite_import_clause(clause: &str, target: &str) -> String {
    let clause = clause.trim();
    if clause.is_empty() {
        return String::new();
    }
    if let Some(rest) = clause.strip_prefix('*') {
        let rest = rest.trim();
        if let Some(alias) = rest.strip_prefix("as") {
            let alias = alias.trim();
            if !alias.is_empty() {
                return format!("const {alias} = {target};");
            }
        }
        return String::new();
    }

    let mut out = String::new();
    if let Some(brace_idx) = clause.find('{') {
        let before = clause[..brace_idx].trim().trim_end_matches(',').trim();
        if !before.is_empty() {
            out.push_str(&format!("const {before} = {target}; "));
        }
        if let Some(close_idx) = clause.rfind('}') {
            let inner = &clause[brace_idx + 1..close_idx];
            let bindings = parse_named_imports(inner);
            if !bindings.is_empty() {
                out.push_str(&format!("const {{ {} }} = {target};", bindings.join(", ")));
            }
        }
    } else {
        out.push_str(&format!("const {clause} = {target};"));
    }
    out
}

fn parse_named_imports(inner: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in inner.split(',') {
        let item = raw.trim();
        if item.is_empty() {
            continue;
        }
        // Skip inline `type Foo` imports
        if item.starts_with("type ") || item.starts_with("type\t") {
            continue;
        }
        let parts: Vec<&str> = item.split_whitespace().collect();
        match parts.as_slice() {
            [name] => out.push((*name).to_string()),
            [orig, "as", alias] => out.push(format!("{orig}: {alias}")),
            _ => {}
        }
    }
    out
}

fn consume_export_stmt(sc: &mut Scanner<'_>, default_export_name: &mut Option<String>) -> String {
    sc.skip_ws();
    let save = sc.pos;
    let next = sc.read_ident();

    if next == "type" && looks_like_ts_type_alias(sc.src, sc.pos) {
        skip_ts_type_alias(sc);
        return String::new();
    }
    if next == "interface" && looks_like_ts_interface(sc.src, sc.pos) {
        skip_ts_interface(sc);
        return String::new();
    }
    if next == "default" {
        sc.skip_ws();
        let after_default = sc.pos;
        let kw = sc.read_ident();
        if kw == "async" {
            sc.skip_ws();
            let kw2 = sc.read_ident();
            if kw2 == "function" {
                sc.skip_ws();
                let name_pos = sc.pos;
                let name = sc.read_ident();
                if !name.is_empty() {
                    *default_export_name = Some(name.to_string());
                    sc.pos = name_pos;
                    let sig = consume_function_header(sc);
                    return format!("async function {sig}");
                }
            }
            sc.pos = after_default;
            return "var __HerbariumDefaultExport = ".to_string();
        }
        if kw == "function" {
            sc.skip_ws();
            let name_pos = sc.pos;
            let name = sc.read_ident();
            if !name.is_empty() {
                *default_export_name = Some(name.to_string());
                sc.pos = name_pos;
                let sig = consume_function_header(sc);
                return format!("function {sig}");
            }
            sc.pos = after_default;
            return "var __HerbariumDefaultExport = ".to_string();
        }
        if kw == "class" {
            sc.skip_ws();
            let name_pos = sc.pos;
            let name = sc.read_ident();
            if !name.is_empty() && name != "extends" {
                *default_export_name = Some(name.to_string());
                sc.pos = name_pos;
                return "class ".to_string();
            }
            sc.pos = after_default;
            return "var __HerbariumDefaultExport = ".to_string();
        }
        sc.pos = after_default;
        return "var __HerbariumDefaultExport = ".to_string();
    }

    if next.is_empty() && matches!(sc.peek_byte(), Some(b'{' | b'*')) {
        // `export { a, b };` or `export * from "...";`
        if sc.peek_byte() == Some(b'{') {
            sc.skip_balanced(b'{', b'}');
        } else {
            sc.pos += 1;
        }
        sc.skip_ws();
        if sc.starts_with("from") {
            sc.advance_bytes(4);
            sc.skip_ws();
            sc.skip_string();
            sc.skip_ws();
        }
        if sc.peek_byte() == Some(b';') {
            sc.pos += 1;
        }
        return String::new();
    }

    // Named export: `export const ...`, `export function ...`, etc.
    // Rewind so the main loop handles `function`, `const`, etc.
    sc.pos = save;
    String::new()
}

fn looks_like_ts_interface(src: &str, pos: usize) -> bool {
    let mut sc = Scanner { src, pos };
    if !sc.peek_byte().is_some_and(|b| b.is_ascii_whitespace()) {
        return false;
    }
    sc.skip_ws();
    let name = sc.read_ident();
    if name.is_empty() {
        return false;
    }
    sc.skip_ws();
    if sc.peek_byte() == Some(b'<') {
        sc.skip_balanced(b'<', b'>');
        sc.skip_ws();
    }
    if sc.starts_with("extends") {
        return true;
    }
    sc.peek_byte() == Some(b'{')
}

fn skip_ts_interface(sc: &mut Scanner<'_>) {
    sc.skip_ws();
    let _ = sc.read_ident();
    while !sc.eof() {
        sc.skip_ws_and_comments();
        if sc.peek_byte() == Some(b'{') {
            sc.skip_balanced(b'{', b'}');
            break;
        }
        if sc.peek_byte() == Some(b'<') {
            sc.skip_balanced(b'<', b'>');
            continue;
        }
        sc.advance_char();
    }
}

fn looks_like_ts_type_alias(src: &str, pos: usize) -> bool {
    let mut sc = Scanner { src, pos };
    if !sc.peek_byte().is_some_and(|b| b.is_ascii_whitespace()) {
        return false;
    }
    sc.skip_ws();
    let name = sc.read_ident();
    if name.is_empty() {
        return false;
    }
    sc.skip_ws();
    if sc.peek_byte() == Some(b'<') {
        sc.skip_balanced(b'<', b'>');
        sc.skip_ws();
    }
    sc.peek_byte() == Some(b'=') && sc.peek_at(1) != Some(b'=')
}

fn skip_ts_type_alias(sc: &mut Scanner<'_>) {
    sc.skip_ws();
    let _ = sc.read_ident();
    sc.skip_ws();
    if sc.peek_byte() == Some(b'<') {
        sc.skip_balanced(b'<', b'>');
        sc.skip_ws();
    }
    if sc.peek_byte() == Some(b'=') {
        sc.pos += 1;
    }
    skip_ts_type_expr(sc, b";", true);
    if sc.peek_byte() == Some(b';') {
        sc.pos += 1;
    }
}

/// Skip a TypeScript type expression until one of `stops` at top-level nesting.
/// When `stop_on_newline` is true, also stops on a newline unless the next
/// non-whitespace token continues the type (`|`, `&`).
fn skip_ts_type_expr(sc: &mut Scanner<'_>, stops: &[u8], stop_on_newline: bool) {
    let mut angle_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;

    while !sc.eof() {
        let Some(b) = sc.peek_byte() else { break };
        if b == b'\'' || b == b'"' {
            sc.skip_string();
            continue;
        }
        if b == b'`' {
            sc.skip_template_raw();
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'/') {
            sc.skip_line_comment();
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'*') {
            sc.skip_block_comment();
            continue;
        }
        let at_top = angle_depth == 0 && paren_depth == 0 && brace_depth == 0 && bracket_depth == 0;
        if at_top {
            // Arrow inside a function type `(x: number) => void`: keep going past `=>`
            // ONLY if we're not stopping on `=>`!
            if b == b'=' && sc.peek_at(1) == Some(b'>') {
                // `=>` in a type (e.g. `const fn: (x: number) => void = ...`) is part of the type,
                // unless caller is parsing a return type before arrow body (handled separately).
                sc.pos += 2;
                continue;
            }
            if stops.contains(&b) {
                break;
            }
            if stop_on_newline && b == b'\n' {
                let mut look = Scanner {
                    src: sc.src,
                    pos: sc.pos + 1,
                };
                look.skip_ws();
                if !matches!(look.peek_byte(), Some(b'|' | b'&')) {
                    break;
                }
            }
        }
        match b {
            b'<' => {
                angle_depth += 1;
                sc.pos += 1;
            }
            b'>' if angle_depth > 0 => {
                angle_depth -= 1;
                sc.pos += 1;
            }
            b'(' => {
                paren_depth += 1;
                sc.pos += 1;
            }
            b')' => {
                if paren_depth == 0 {
                    break;
                }
                paren_depth -= 1;
                sc.pos += 1;
            }
            b'{' => {
                brace_depth += 1;
                sc.pos += 1;
            }
            b'}' => {
                if brace_depth == 0 {
                    break;
                }
                brace_depth -= 1;
                sc.pos += 1;
            }
            b'[' => {
                bracket_depth += 1;
                sc.pos += 1;
            }
            b']' => {
                if bracket_depth == 0 {
                    break;
                }
                bracket_depth -= 1;
                sc.pos += 1;
            }
            _ => {
                sc.advance_char();
            }
        }
    }
}

/// Skip a return type annotation after `)` stopping at `{` or `=>` (at top-level).
fn skip_return_type(sc: &mut Scanner<'_>, stop_at_arrow: bool) {
    let mut angle_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;

    while !sc.eof() {
        let Some(b) = sc.peek_byte() else { break };
        if b == b'\'' || b == b'"' {
            sc.skip_string();
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'/') {
            sc.skip_line_comment();
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'*') {
            sc.skip_block_comment();
            continue;
        }
        let at_top = angle_depth == 0 && paren_depth == 0 && brace_depth == 0 && bracket_depth == 0;
        if at_top {
            if stop_at_arrow && b == b'=' && sc.peek_at(1) == Some(b'>') {
                break;
            }
            if !stop_at_arrow && b == b'{' {
                break;
            }
            if matches!(b, b';' | b')' | b',') {
                break;
            }
        }
        match b {
            b'<' => {
                angle_depth += 1;
                sc.pos += 1;
            }
            b'>' if angle_depth > 0 => {
                angle_depth -= 1;
                sc.pos += 1;
            }
            b'(' => {
                paren_depth += 1;
                sc.pos += 1;
            }
            b')' => {
                if paren_depth == 0 {
                    break;
                }
                paren_depth -= 1;
                sc.pos += 1;
            }
            b'{' => {
                brace_depth += 1;
                sc.pos += 1;
            }
            b'}' => {
                if brace_depth == 0 {
                    break;
                }
                brace_depth -= 1;
                sc.pos += 1;
            }
            b'[' => {
                bracket_depth += 1;
                sc.pos += 1;
            }
            b']' => {
                if bracket_depth == 0 {
                    break;
                }
                bracket_depth -= 1;
                sc.pos += 1;
            }
            _ => {
                sc.advance_char();
            }
        }
    }
}

/// Consume `function` signature after the `function` keyword:
/// optional `*`, optional name, optional `<T>`, `(params)`, optional `: RetType`.
fn consume_function_header(sc: &mut Scanner<'_>) -> String {
    let mut out = String::new();
    let ws_start = sc.pos;
    sc.skip_ws();
    out.push_str(&sc.src[ws_start..sc.pos]);

    if sc.peek_byte() == Some(b'*') {
        out.push('*');
        sc.pos += 1;
        let ws2 = sc.pos;
        sc.skip_ws();
        out.push_str(&sc.src[ws2..sc.pos]);
    }

    let name = sc.read_ident();
    out.push_str(name);
    let ws3 = sc.pos;
    sc.skip_ws();

    // Strip generic `<T, U>` on function declaration
    if sc.peek_byte() == Some(b'<') {
        sc.skip_balanced(b'<', b'>');
        sc.skip_ws();
    } else {
        out.push_str(&sc.src[ws3..sc.pos]);
    }

    if sc.peek_byte() == Some(b'(') {
        let raw_params = sc.skip_balanced(b'(', b')');
        let inner = raw_params
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or("");
        out.push('(');
        out.push_str(&clean_param_list(inner));
        out.push(')');
    }

    let after_params = sc.pos;
    sc.skip_ws();
    if sc.peek_byte() == Some(b':') {
        sc.pos += 1;
        skip_return_type(sc, false);
        out.push(' ');
    } else {
        sc.pos = after_params;
    }

    out
}

/// If `(` at `pos` is the parameter list of an arrow function `(params): Ret =>`,
/// return `(cleaned_params_and_arrow, pos_after_arrow)`.
fn try_clean_arrow_params(src: &str, pos: usize) -> Option<(String, usize)> {
    let mut sc = Scanner { src, pos };
    let raw_params = sc.skip_balanced(b'(', b')');
    if !raw_params.starts_with('(') || !raw_params.ends_with(')') {
        return None;
    }
    sc.skip_ws();
    if sc.peek_byte() == Some(b':') {
        sc.pos += 1;
        skip_return_type(&mut sc, true);
        sc.skip_ws();
    }
    if sc.peek_byte() == Some(b'=') && sc.peek_at(1) == Some(b'>') {
        sc.pos += 2;
        let inner = &raw_params[1..raw_params.len() - 1];
        let cleaned = clean_param_list(inner);
        return Some((format!("({cleaned}) =>"), sc.pos));
    }
    None
}

fn clean_param_list(inner: &str) -> String {
    let mut parts = Vec::new();
    let mut sc = Scanner::new(inner);
    let mut part_start = 0usize;
    let mut paren = 0usize;
    let mut brace = 0usize;
    let mut bracket = 0usize;
    let mut angle = 0usize;

    while !sc.eof() {
        match sc.peek_byte() {
            Some(b'\'' | b'"') => {
                sc.skip_string();
            }
            Some(b'`') => {
                sc.skip_template_raw();
            }
            Some(b'/') if sc.peek_at(1) == Some(b'/') => {
                sc.skip_line_comment();
            }
            Some(b'/') if sc.peek_at(1) == Some(b'*') => {
                sc.skip_block_comment();
            }
            Some(b'(') => {
                paren += 1;
                sc.pos += 1;
            }
            Some(b')') => {
                paren = paren.saturating_sub(1);
                sc.pos += 1;
            }
            Some(b'{') => {
                brace += 1;
                sc.pos += 1;
            }
            Some(b'}') => {
                brace = brace.saturating_sub(1);
                sc.pos += 1;
            }
            Some(b'[') => {
                bracket += 1;
                sc.pos += 1;
            }
            Some(b']') => {
                bracket = bracket.saturating_sub(1);
                sc.pos += 1;
            }
            Some(b'<') => {
                angle += 1;
                sc.pos += 1;
            }
            Some(b'>') if angle > 0 => {
                angle -= 1;
                sc.pos += 1;
            }
            Some(b',') if paren == 0 && brace == 0 && bracket == 0 && angle == 0 => {
                parts.push(clean_single_param(&inner[part_start..sc.pos]));
                sc.pos += 1;
                part_start = sc.pos;
            }
            _ => {
                sc.advance_char();
            }
        }
    }
    let tail = &inner[part_start..];
    if !tail.trim().is_empty() {
        parts.push(clean_single_param(tail));
    }
    parts.join(", ")
}

fn clean_single_param(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut sc = Scanner::new(trimmed);
    let mut out = String::new();

    if sc.starts_with("...") {
        out.push_str("...");
        sc.advance_bytes(3);
        sc.skip_ws();
    }

    match sc.peek_byte() {
        Some(b'{') => {
            out.push_str(sc.skip_balanced(b'{', b'}'));
        }
        Some(b'[') => {
            out.push_str(sc.skip_balanced(b'[', b']'));
        }
        _ => {
            let name = sc.read_ident();
            out.push_str(name);
        }
    }

    sc.skip_ws();
    // Optional parameter marker `foo?: string`
    if sc.peek_byte() == Some(b'?') {
        sc.pos += 1;
        sc.skip_ws();
    }
    // Type annotation `: Type`
    if sc.peek_byte() == Some(b':') {
        sc.pos += 1;
        skip_ts_type_expr(&mut sc, b"=", false);
    }
    // Keep default value `= expr` if present
    let rest = sc.rest().trim();
    if !rest.is_empty() {
        out.push(' ');
        out.push_str(rest);
    }
    out
}

/// After `const`/`let`/`var`, strip a `: Type` annotation on the variable binding
/// before `=` or `;` (leaving everything else untouched).
fn consume_var_binding_type(sc: &mut Scanner<'_>) -> String {
    let src = sc.src;
    let start = sc.pos;
    sc.skip_ws();
    let ws = &src[start..sc.pos];
    let binding_start = sc.pos;
    match sc.peek_byte() {
        Some(b'{') => {
            sc.skip_balanced(b'{', b'}');
        }
        Some(b'[') => {
            sc.skip_balanced(b'[', b']');
        }
        _ => {
            let ident = sc.read_ident();
            if ident.is_empty() {
                sc.pos = start;
                return String::new();
            }
        }
    }
    let binding = &src[binding_start..sc.pos];
    let after_binding = sc.pos;
    sc.skip_ws();
    if sc.peek_byte() == Some(b':') && sc.peek_at(1) != Some(b':') {
        sc.pos += 1;
        skip_ts_type_expr(sc, b"=;,", true);
        return format!("{ws}{binding} ");
    }
    sc.pos = after_binding;
    format!("{ws}{binding}")
}

/// Try to skip a TypeScript generic argument list `<TypeArgs>` immediately
/// followed by `(`. Returns the new position right at `(` if valid.
fn try_skip_call_generic(src: &str, pos: usize) -> Option<usize> {
    let mut sc = Scanner { src, pos };
    if sc.peek_byte() != Some(b'<') {
        return None;
    }
    // Immediate next char must look like a type start (no leading space so `a< b` isn't matched).
    let next = sc.src[pos + 1..].chars().next()?;
    if !(is_ident_start(next) || matches!(next, '{' | '[' | '(' | '\'' | '"')) {
        return None;
    }
    sc.pos += 1;
    let mut angle = 1usize;
    let mut paren = 0usize;
    let mut brace = 0usize;
    let mut bracket = 0usize;

    while !sc.eof() && angle > 0 {
        match sc.peek_byte() {
            Some(b'\'' | b'"') => {
                sc.skip_string();
            }
            Some(b';') => return None,
            Some(b'&') if sc.peek_at(1) == Some(b'&') => return None,
            Some(b'|') if sc.peek_at(1) == Some(b'|') => return None,
            Some(b'=') if sc.peek_at(1) == Some(b'>') => {
                sc.pos += 2;
            }
            Some(b'<') => {
                angle += 1;
                sc.pos += 1;
            }
            Some(b'>') => {
                angle -= 1;
                sc.pos += 1;
            }
            Some(b'(') => {
                paren += 1;
                sc.pos += 1;
            }
            Some(b')') => {
                if paren == 0 {
                    return None;
                }
                paren -= 1;
                sc.pos += 1;
            }
            Some(b'{') => {
                brace += 1;
                sc.pos += 1;
            }
            Some(b'}') => {
                if brace == 0 {
                    return None;
                }
                brace -= 1;
                sc.pos += 1;
            }
            Some(b'[') => {
                bracket += 1;
                sc.pos += 1;
            }
            Some(b']') => {
                if bracket == 0 {
                    return None;
                }
                bracket -= 1;
                sc.pos += 1;
            }
            _ => {
                sc.advance_char();
            }
        }
    }

    if angle == 0 && paren == 0 && brace == 0 && bracket == 0 && sc.peek_byte() == Some(b'(') {
        Some(sc.pos)
    } else {
        None
    }
}

/* --------------------------- Stage 2: JSX -> __h(...) Transpiler */

fn transpile_jsx(source: &str) -> String {
    let mut sc = Scanner::new(source);
    let mut out = String::with_capacity(source.len() + 256);
    transpile_js_segment(&mut sc, &mut out, false);
    out
}

/// Transpile JS (converting any JSX in expression position to `__h(...)`).
/// If `stop_on_close_brace` is true, stops when encountering a `}` at brace depth 0
/// (leaving `}` unconsumed for the caller).
fn transpile_js_segment(sc: &mut Scanner<'_>, out: &mut String, stop_on_close_brace: bool) {
    let mut brace_depth = 0usize;
    let mut expr_allowed = true;

    while !sc.eof() {
        let Some(b) = sc.peek_byte() else { break };

        if b == b'\'' || b == b'"' {
            out.push_str(sc.skip_string());
            expr_allowed = false;
            continue;
        }
        if b == b'`' {
            transpile_template_literal(sc, out);
            expr_allowed = false;
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'/') {
            out.push_str(sc.skip_line_comment());
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'*') {
            out.push_str(sc.skip_block_comment());
            continue;
        }
        if b == b'/' && expr_allowed {
            out.push_str(sc.skip_regex());
            expr_allowed = false;
            continue;
        }

        if b == b'}' {
            if stop_on_close_brace && brace_depth == 0 {
                break;
            }
            brace_depth = brace_depth.saturating_sub(1);
            out.push('}');
            sc.pos += 1;
            expr_allowed = true;
            continue;
        }
        if b == b'{' {
            brace_depth += 1;
            out.push('{');
            sc.pos += 1;
            expr_allowed = true;
            continue;
        }

        if b == b'<' && expr_allowed && looks_like_jsx_start(sc.src, sc.pos) {
            let jsx = parse_jsx_element(sc);
            out.push_str(&jsx);
            expr_allowed = false;
            continue;
        }

        if b.is_ascii_whitespace() {
            out.push(b as char);
            sc.pos += 1;
            continue;
        }

        if is_ident_start(sc.peek().unwrap_or('\0')) {
            let ident = sc.read_ident();
            out.push_str(ident);
            expr_allowed = is_expr_keyword(ident);
            continue;
        }

        if b.is_ascii_digit() {
            while let Some(c) = sc.peek_byte() {
                if c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_') {
                    out.push(c as char);
                    sc.pos += 1;
                } else {
                    break;
                }
            }
            expr_allowed = false;
            continue;
        }

        match b {
            b')' | b']' => {
                out.push(b as char);
                sc.pos += 1;
                expr_allowed = false;
            }
            b'+' if sc.peek_at(1) == Some(b'+') => {
                out.push_str("++");
                sc.pos += 2;
                expr_allowed = false;
            }
            b'-' if sc.peek_at(1) == Some(b'-') => {
                out.push_str("--");
                sc.pos += 2;
                expr_allowed = false;
            }
            b'=' if sc.peek_at(1) == Some(b'>') => {
                out.push_str("=>");
                sc.pos += 2;
                expr_allowed = true;
            }
            b'(' | b'[' | b',' | b';' | b':' | b'?' | b'=' | b'!' | b'~' | b'+' | b'-' | b'*'
            | b'/' | b'%' | b'&' | b'|' | b'^' | b'<' | b'>' => {
                out.push(b as char);
                sc.pos += 1;
                expr_allowed = true;
            }
            _ => {
                if let Some(ch) = sc.advance_char() {
                    out.push(ch);
                }
                expr_allowed = false;
            }
        }
    }
}

fn transpile_template_literal(sc: &mut Scanner<'_>, out: &mut String) {
    if sc.peek_byte() != Some(b'`') {
        return;
    }
    out.push('`');
    sc.pos += 1;
    while !sc.eof() {
        match sc.peek_byte() {
            Some(b'\\') => {
                out.push('\\');
                sc.pos += 1;
                if let Some(ch) = sc.advance_char() {
                    out.push(ch);
                }
            }
            Some(b'`') => {
                out.push('`');
                sc.pos += 1;
                break;
            }
            Some(b'$') if sc.peek_at(1) == Some(b'{') => {
                out.push_str("${");
                sc.pos += 2;
                transpile_js_segment(sc, out, true);
                if sc.peek_byte() == Some(b'}') {
                    out.push('}');
                    sc.pos += 1;
                }
            }
            _ => {
                if let Some(ch) = sc.advance_char() {
                    out.push(ch);
                }
            }
        }
    }
}

fn looks_like_jsx_start(src: &str, pos: usize) -> bool {
    let bytes = src.as_bytes();
    if bytes.get(pos) != Some(&b'<') {
        return false;
    }
    let Some(&next) = bytes.get(pos + 1) else {
        return false;
    };
    // Fragment `<>`
    if next == b'>' {
        return true;
    }
    // Tag `<TagName`
    if !(next.is_ascii_alphabetic() || next == b'_' || next == b'$') {
        return false;
    }
    let mut i = pos + 2;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric()
            || matches!(bytes[i], b'_' | b'$' | b'.' | b'-' | b':'))
    {
        i += 1;
    }
    // Must be followed by whitespace, `>`, or `/` (not `,`, `;`, `=`, etc.)
    matches!(
        bytes.get(i),
        Some(b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\r')
    )
}

enum JsxAttr {
    Prop(String, String),
    Spread(String),
}

fn parse_jsx_element(sc: &mut Scanner<'_>) -> String {
    debug_assert_eq!(sc.peek_byte(), Some(b'<'));
    let src = sc.src;
    sc.pos += 1;

    // Fragment `<> ... </>`
    if sc.peek_byte() == Some(b'>') {
        sc.pos += 1;
        let children = parse_jsx_children(sc, "");
        return format_h_call("__Fragment", "null", &children);
    }

    // Tag name
    let tag_start = sc.pos;
    while let Some(b) = sc.peek_byte() {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | b'.' | b'-' | b':') {
            sc.pos += 1;
        } else {
            break;
        }
    }
    let tag_name = &src[tag_start..sc.pos];
    let tag_expr = if tag_name
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_lowercase)
        && !tag_name.contains('.')
    {
        js_string_literal(tag_name)
    } else {
        tag_name.to_string()
    };

    // Attributes
    let mut attrs = Vec::new();
    let mut self_closing = false;

    loop {
        sc.skip_ws_and_comments();
        if sc.eof() {
            break;
        }
        if sc.starts_with("/>") {
            sc.advance_bytes(2);
            self_closing = true;
            break;
        }
        if sc.peek_byte() == Some(b'>') {
            sc.pos += 1;
            break;
        }
        if sc.peek_byte() == Some(b'{') {
            sc.pos += 1;
            let mut expr = String::new();
            transpile_js_segment(sc, &mut expr, true);
            if sc.peek_byte() == Some(b'}') {
                sc.pos += 1;
            }
            let trimmed = expr.trim();
            if let Some(spread) = trimmed.strip_prefix("...") {
                attrs.push(JsxAttr::Spread(spread.trim().to_string()));
            }
            continue;
        }

        // Attribute name
        let name_start = sc.pos;
        while let Some(b) = sc.peek_byte() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | b'-' | b':') {
                sc.pos += 1;
            } else {
                break;
            }
        }
        let attr_name = &src[name_start..sc.pos];
        if attr_name.is_empty() {
            // Avoid infinite loop on malformed markup
            sc.advance_char();
            continue;
        }

        sc.skip_ws();
        if sc.peek_byte() == Some(b'=') {
            sc.pos += 1;
            sc.skip_ws();
            let val = match sc.peek_byte() {
                Some(b'"' | b'\'') => {
                    let raw = sc.skip_string();
                    let inner = if raw.len() >= 2 {
                        &raw[1..raw.len() - 1]
                    } else {
                        ""
                    };
                    js_string_literal(&decode_html_entities(inner))
                }
                Some(b'{') => {
                    sc.pos += 1;
                    let mut expr = String::new();
                    transpile_js_segment(sc, &mut expr, true);
                    if sc.peek_byte() == Some(b'}') {
                        sc.pos += 1;
                    }
                    let t = expr.trim();
                    if t.is_empty() {
                        "undefined".to_string()
                    } else {
                        t.to_string()
                    }
                }
                _ => "true".to_string(),
            };
            attrs.push(JsxAttr::Prop(attr_name.to_string(), val));
        } else {
            attrs.push(JsxAttr::Prop(attr_name.to_string(), "true".to_string()));
        }
    }

    let props_expr = format_props(&attrs);
    if self_closing {
        return format_h_call(&tag_expr, &props_expr, &[]);
    }

    let children = parse_jsx_children(sc, tag_name);
    format_h_call(&tag_expr, &props_expr, &children)
}

fn format_props(attrs: &[JsxAttr]) -> String {
    if attrs.is_empty() {
        return "null".to_string();
    }
    let has_spread = attrs.iter().any(|a| matches!(a, JsxAttr::Spread(_)));
    if !has_spread {
        let mut out = String::from("{");
        for (idx, attr) in attrs.iter().enumerate() {
            if let JsxAttr::Prop(k, v) = attr {
                if idx > 0 {
                    out.push_str(", ");
                }
                out.push_str(&js_string_literal(k));
                out.push_str(": ");
                out.push_str(v);
            }
        }
        out.push('}');
        return out;
    }

    let mut args = vec!["{}".to_string()];
    let mut pending: Vec<String> = Vec::new();
    for attr in attrs {
        match attr {
            JsxAttr::Prop(k, v) => {
                pending.push(format!("{}: {v}", js_string_literal(k)));
            }
            JsxAttr::Spread(expr) => {
                if !pending.is_empty() {
                    args.push(format!("{{{}}}", pending.join(", ")));
                    pending.clear();
                }
                args.push(expr.clone());
            }
        }
    }
    if !pending.is_empty() {
        args.push(format!("{{{}}}", pending.join(", ")));
    }
    format!("Object.assign({})", args.join(", "))
}

fn format_h_call(tag_expr: &str, props_expr: &str, children: &[String]) -> String {
    let mut out = String::with_capacity(tag_expr.len() + props_expr.len() + 16);
    out.push_str("__h(");
    out.push_str(tag_expr);
    out.push_str(", ");
    out.push_str(props_expr);
    for child in children {
        out.push_str(", ");
        out.push_str(child);
    }
    out.push(')');
    out
}

fn parse_jsx_children(sc: &mut Scanner<'_>, _tag_name: &str) -> Vec<String> {
    let mut children = Vec::new();
    while !sc.eof() {
        if sc.starts_with("</") {
            sc.advance_bytes(2);
            while !sc.eof() && sc.peek_byte() != Some(b'>') {
                sc.advance_char();
            }
            if sc.peek_byte() == Some(b'>') {
                sc.pos += 1;
            }
            break;
        }
        if sc.peek_byte() == Some(b'<') {
            if sc.starts_with("<!--") {
                sc.advance_bytes(4);
                while !sc.eof() && !sc.starts_with("-->") {
                    sc.advance_char();
                }
                if sc.starts_with("-->") {
                    sc.advance_bytes(3);
                }
                continue;
            }
            if looks_like_jsx_start(sc.src, sc.pos) {
                children.push(parse_jsx_element(sc));
                continue;
            }
        }
        if sc.peek_byte() == Some(b'{') {
            sc.pos += 1;
            let mut expr = String::new();
            transpile_js_segment(sc, &mut expr, true);
            if sc.peek_byte() == Some(b'}') {
                sc.pos += 1;
            }
            let stripped = strip_js_comments(&expr);
            if !stripped.trim().is_empty() {
                children.push(expr.trim().to_string());
            }
            continue;
        }

        // Plain JSX text until `<` or `{`
        let text_start = sc.pos;
        if sc.peek_byte() == Some(b'<') {
            sc.pos += 1;
        }
        while !sc.eof() {
            match sc.peek_byte() {
                Some(b'<' | b'{') => break,
                _ => {
                    sc.advance_char();
                }
            }
        }
        let raw_text = &sc.src[text_start..sc.pos];
        if let Some(normalized) = normalize_jsx_text(raw_text) {
            children.push(js_string_literal(&normalized));
        }
    }
    children
}

fn strip_js_comments(code: &str) -> String {
    let mut sc = Scanner::new(code);
    let mut out = String::with_capacity(code.len());
    while !sc.eof() {
        match sc.peek_byte() {
            Some(b'\'' | b'"') => out.push_str(sc.skip_string()),
            Some(b'`') => out.push_str(sc.skip_template_raw()),
            Some(b'/') if sc.peek_at(1) == Some(b'/') => {
                sc.skip_line_comment();
            }
            Some(b'/') if sc.peek_at(1) == Some(b'*') => {
                sc.skip_block_comment();
            }
            _ => {
                if let Some(ch) = sc.advance_char() {
                    out.push(ch);
                }
            }
        }
    }
    out
}

/// Standard JSX text whitespace normalization (matches Babel/esbuild):
/// collapses multiline indentation while preserving inline single spaces.
fn normalize_jsx_text(raw: &str) -> Option<String> {
    if !raw.contains('\n') && !raw.contains('\r') {
        if raw.is_empty() {
            return None;
        }
        return Some(decode_html_entities(raw));
    }
    let lines: Vec<&str> = raw.split('\n').collect();
    let last_idx = lines.len().saturating_sub(1);
    let mut kept = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let mut s = line.trim_end_matches('\r');
        if idx > 0 {
            s = s.trim_start_matches([' ', '\t']);
        }
        if idx < last_idx {
            s = s.trim_end_matches([' ', '\t']);
        }
        if !s.is_empty() {
            kept.push(s);
        }
    }
    if kept.is_empty() {
        return None;
    }
    Some(decode_html_entities(&kept.join(" ")))
}

fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            if let Some(decoded) = decode_entity(entity) {
                out.push_str(&decoded);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn decode_entity(entity: &str) -> Option<String> {
    if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        let code = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    if let Some(dec) = entity.strip_prefix('#') {
        let code = dec.parse::<u32>().ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    let s = match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{00a0}",
        "mdash" => "\u{2014}",
        "ndash" => "\u{2013}",
        "rarr" => "\u{2192}",
        "larr" => "\u{2190}",
        "uarr" => "\u{2191}",
        "darr" => "\u{2193}",
        "times" => "\u{00d7}",
        "divide" => "\u{00f7}",
        "plusmn" => "\u{00b1}",
        "bull" => "\u{2022}",
        "hellip" => "\u{2026}",
        "copy" => "\u{00a9}",
        "reg" => "\u{00ae}",
        "trade" => "\u{2122}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "ldquo" => "\u{201c}",
        "rdquo" => "\u{201d}",
        _ => return None,
    };
    Some(s.to_string())
}

/* --------------------- Stage 3: Post-JSX TS Assertions (`as Type`, `!.`) */

fn strip_post_jsx_ts(source: &str) -> String {
    let mut sc = Scanner::new(source);
    let mut out = String::with_capacity(source.len());
    let mut expr_allowed = true;

    while !sc.eof() {
        let Some(b) = sc.peek_byte() else { break };

        if b == b'\'' || b == b'"' {
            out.push_str(sc.skip_string());
            expr_allowed = false;
            continue;
        }
        if b == b'`' {
            out.push_str(sc.skip_template_raw());
            expr_allowed = false;
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'/') {
            out.push_str(sc.skip_line_comment());
            continue;
        }
        if b == b'/' && sc.peek_at(1) == Some(b'*') {
            out.push_str(sc.skip_block_comment());
            continue;
        }
        if b == b'/' && expr_allowed {
            out.push_str(sc.skip_regex());
            expr_allowed = false;
            continue;
        }

        // Non-null assertion before member/index access: `ref.current!.focus()` -> `ref.current.focus()`
        if b == b'!' && !expr_allowed && matches!(sc.peek_at(1), Some(b'.' | b'[')) {
            sc.pos += 1;
            continue;
        }

        if is_ident_start(sc.peek().unwrap_or('\0')) {
            let ident = sc.read_ident();
            if ident == "as" && !expr_allowed && looks_like_as_type(sc.src, sc.pos) {
                while out.ends_with(' ') || out.ends_with('\t') {
                    out.pop();
                }
                skip_as_type_rhs(&mut sc);
                continue;
            }
            out.push_str(ident);
            expr_allowed = is_expr_keyword(ident);
            continue;
        }

        if b.is_ascii_whitespace() {
            out.push(b as char);
            sc.pos += 1;
            continue;
        }

        match b {
            b')' | b']' => {
                out.push(b as char);
                sc.pos += 1;
                expr_allowed = false;
            }
            b'(' | b'[' | b'{' | b'}' | b',' | b';' | b':' | b'?' | b'=' | b'!' | b'~' | b'+'
            | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^' | b'<' | b'>' => {
                out.push(b as char);
                sc.pos += 1;
                expr_allowed = true;
            }
            _ => {
                if let Some(ch) = sc.advance_char() {
                    out.push(ch);
                }
                expr_allowed = false;
            }
        }
    }

    out
}

fn looks_like_as_type(src: &str, pos: usize) -> bool {
    let mut sc = Scanner { src, pos };
    if !sc.peek_byte().is_some_and(|b| b.is_ascii_whitespace()) {
        return false;
    }
    sc.skip_ws();
    let Some(ch) = sc.peek() else { return false };
    is_ident_start(ch) || matches!(ch, '{' | '[' | '(')
}

fn skip_as_type_rhs(sc: &mut Scanner<'_>) {
    sc.skip_ws();
    let mut angle = 0usize;
    let mut paren = 0usize;
    let mut brace = 0usize;
    let mut bracket = 0usize;

    while !sc.eof() {
        let Some(b) = sc.peek_byte() else { break };
        if b == b'\'' || b == b'"' {
            sc.skip_string();
            continue;
        }
        let at_top = angle == 0 && paren == 0 && brace == 0 && bracket == 0;
        if at_top {
            if matches!(
                b,
                b')' | b']' | b'}' | b',' | b';' | b':' | b'?' | b'=' | b'\n'
            ) {
                break;
            }
            if b == b'&' && sc.peek_at(1) == Some(b'&') {
                break;
            }
            if b == b'|' && sc.peek_at(1) == Some(b'|') {
                break;
            }
        }
        match b {
            b'<' => {
                angle += 1;
                sc.pos += 1;
            }
            b'>' if angle > 0 => {
                angle -= 1;
                sc.pos += 1;
            }
            b'(' => {
                paren += 1;
                sc.pos += 1;
            }
            b')' => {
                if paren == 0 {
                    break;
                }
                paren -= 1;
                sc.pos += 1;
            }
            b'{' => {
                brace += 1;
                sc.pos += 1;
            }
            b'}' => {
                if brace == 0 {
                    break;
                }
                brace -= 1;
                sc.pos += 1;
            }
            b'[' => {
                bracket += 1;
                sc.pos += 1;
            }
            b']' => {
                if bracket == 0 {
                    break;
                }
                bracket -= 1;
                sc.pos += 1;
            }
            _ => {
                sc.advance_char();
            }
        }
    }
}

/* ------------------------------------------- Embedded Offline Runtime JS */

const REACT_RUNTIME: &str = r##"(function() {
  "use strict";
  var SVG_NS = "http://www.w3.org/2000/svg";
  var Fragment = Symbol.for("herbarium.fragment");
  var TEXT_TYPE = "#text";

  var UNITLESS_CSS = {
    animationIterationCount: 1, columnCount: 1, fillOpacity: 1, flex: 1,
    flexGrow: 1, flexShrink: 1, fontWeight: 1, gridArea: 1, gridColumn: 1,
    gridColumnEnd: 1, gridColumnStart: 1, gridRow: 1, gridRowEnd: 1,
    gridRowStart: 1, lineHeight: 1, opacity: 1, order: 1, orphans: 1,
    scale: 1, strokeDashoffset: 1, strokeOpacity: 1, strokeWidth: 1,
    widows: 1, zIndex: 1, zoom: 1
  };

  var SVG_ATTR_MAP = {
    strokeWidth: "stroke-width",
    strokeLinecap: "stroke-linecap",
    strokeLinejoin: "stroke-linejoin",
    strokeDasharray: "stroke-dasharray",
    strokeDashoffset: "stroke-dashoffset",
    strokeOpacity: "stroke-opacity",
    strokeMiterlimit: "stroke-miterlimit",
    fillRule: "fill-rule",
    fillOpacity: "fill-opacity",
    clipRule: "clip-rule",
    clipPath: "clip-path",
    textAnchor: "text-anchor",
    dominantBaseline: "dominant-baseline",
    alignmentBaseline: "alignment-baseline",
    fontSize: "font-size",
    fontWeight: "font-weight",
    fontFamily: "font-family",
    letterSpacing: "letter-spacing",
    stopColor: "stop-color",
    stopOpacity: "stop-opacity",
    markerEnd: "marker-end",
    markerStart: "marker-start",
    markerMid: "marker-mid",
    colorInterpolationFilters: "color-interpolation-filters",
    xlinkHref: "xlink:href"
  };

  function flattenChildren(raw, out) {
    for (var i = 0; i < raw.length; i++) {
      var c = raw[i];
      if (c === null || c === undefined || typeof c === "boolean") continue;
      if (Array.isArray(c)) {
        flattenChildren(c, out);
      } else if (typeof c === "object" && c.$$v === 1) {
        out.push(c);
      } else {
        out.push({
          $$v: 1,
          type: TEXT_TYPE,
          props: { nodeValue: String(c) },
          key: null,
          ref: null,
          children: []
        });
      }
    }
    return out;
  }

  function createElement(type, config) {
    var props = {};
    var key = null;
    var ref = null;
    if (config) {
      for (var k in config) {
        if (!Object.prototype.hasOwnProperty.call(config, k)) continue;
        if (k === "key") key = config[k] == null ? null : String(config[k]);
        else if (k === "ref") ref = config[k];
        else props[k] = config[k];
      }
    }
    var rawChildren = [];
    if (arguments.length > 2) {
      for (var i = 2; i < arguments.length; i++) rawChildren.push(arguments[i]);
      props.children = rawChildren.length === 1 ? rawChildren[0] : rawChildren;
    } else if (props.children !== undefined) {
      rawChildren = Array.isArray(props.children) ? props.children : [props.children];
    }
    var children = flattenChildren(rawChildren, []);
    return {
      $$v: 1,
      type: type,
      props: props,
      key: key,
      ref: ref,
      children: children
    };
  }

  function cloneElement(el, config) {
    if (!el || el.$$v !== 1) return el;
    var merged = Object.assign({}, el.props, config || {});
    if (config && config.key === undefined && el.key !== null) merged.key = el.key;
    if (config && config.ref === undefined && el.ref !== null) merged.ref = el.ref;
    if (arguments.length > 2) {
      var args = [el.type, merged];
      for (var i = 2; i < arguments.length; i++) args.push(arguments[i]);
      return createElement.apply(null, args);
    }
    return createElement(el.type, merged);
  }

  function isValidElement(el) {
    return !!(el && typeof el === "object" && el.$$v === 1 && el.type !== TEXT_TYPE);
  }

  var Children = {
    toArray: function(c) {
      return flattenChildren(Array.isArray(c) ? c : [c], []);
    },
    map: function(c, fn) {
      if (c == null) return c;
      return Children.toArray(c).map(fn);
    },
    forEach: function(c, fn) {
      if (c == null) return;
      Children.toArray(c).forEach(fn);
    },
    count: function(c) {
      return Children.toArray(c).length;
    },
    only: function(c) {
      var arr = Children.toArray(c);
      if (arr.length !== 1) throw new Error("React.Children.only expected a single child.");
      return arr[0];
    }
  };

  function shallowEqual(a, b) {
    if (Object.is(a, b)) return true;
    if (!a || !b || typeof a !== "object" || typeof b !== "object") return false;
    var ka = Object.keys(a);
    var kb = Object.keys(b);
    if (ka.length !== kb.length) return false;
    for (var i = 0; i < ka.length; i++) {
      var k = ka[i];
      if (!Object.prototype.hasOwnProperty.call(b, k) || !Object.is(a[k], b[k])) return false;
    }
    return true;
  }

  function depsChanged(prev, next) {
    if (!prev || !next) return true;
    if (prev.length !== next.length) return true;
    for (var i = 0; i < prev.length; i++) {
      if (!Object.is(prev[i], next[i])) return true;
    }
    return false;
  }

  function Component(props) {
    this.props = props;
    this.state = {};
  }
  Component.prototype.isReactComponent = true;
  Component.prototype.setState = function(partial, cb) {
    var next = typeof partial === "function" ? partial(this.state, this.props) : partial;
    if (next && typeof next === "object") {
      this.state = Object.assign({}, this.state, next);
    }
    if (typeof cb === "function") pendingCallbacks.push(cb);
    scheduleRender();
  };
  Component.prototype.forceUpdate = function(cb) {
    if (typeof cb === "function") pendingCallbacks.push(cb);
    scheduleRender();
  };

  function memo(type, compare) {
    return { $$memo: true, type: type, compare: compare || shallowEqual };
  }

  function forwardRef(render) {
    return { $$forwardRef: true, render: render };
  }

  var contextCounter = 0;
  function createContext(defaultValue) {
    var id = "__ctx_" + (++contextCounter);
    var ctx = { _id: id, _defaultValue: defaultValue };
    ctx.Provider = { $$ctxProvider: true, $$ctx: ctx };
    ctx.Consumer = function(props) {
      var val = useContext(ctx);
      return typeof props.children === "function" ? props.children(val) : null;
    };
    return ctx;
  }

  // Runtime state
  var currentInst = null;
  var hookIndex = 0;
  var contextStack = [];
  var pendingLayoutEffects = [];
  var pendingEffects = [];
  var pendingCallbacks = [];
  var rootEntry = null;
  var rootContainer = null;
  var rootInst = null;
  var renderScheduled = false;
  var idCounter = 0;

  function scheduleRender() {
    if (renderScheduled || !rootContainer || !rootEntry) return;
    renderScheduled = true;
    Promise.resolve().then(flushRender);
  }

  function flushRender() {
    renderScheduled = false;
    if (!rootContainer || !rootEntry) return;
    try {
      var vnode = createElement(rootEntry, null);
      rootInst = reconcileOne(rootInst, vnode, rootContainer, false, null);
      runLayoutEffects();
      schedulePassiveEffects();
    } catch (err) {
      renderError(rootContainer, err);
    }
  }

  function runLayoutEffects() {
    var list = pendingLayoutEffects.splice(0);
    for (var i = 0; i < list.length; i++) {
      var slot = list[i];
      if (typeof slot.cleanup === "function") {
        try { slot.cleanup(); } catch (e) {}
        slot.cleanup = null;
      }
      if (typeof slot.effect === "function") {
        var res = slot.effect();
        if (typeof res === "function") slot.cleanup = res;
      }
    }
    var cbs = pendingCallbacks.splice(0);
    for (var j = 0; j < cbs.length; j++) {
      try { cbs[j](); } catch (e) {}
    }
  }

  function schedulePassiveEffects() {
    if (pendingEffects.length === 0) return;
    var list = pendingEffects.splice(0);
    setTimeout(function() {
      for (var i = 0; i < list.length; i++) {
        var slot = list[i];
        if (slot.unmounted) continue;
        if (typeof slot.cleanup === "function") {
          try { slot.cleanup(); } catch (e) {}
          slot.cleanup = null;
        }
        if (typeof slot.effect === "function") {
          try {
            var res = slot.effect();
            if (typeof res === "function") slot.cleanup = res;
          } catch (err) {
            if (rootContainer) renderError(rootContainer, err);
          }
        }
      }
    }, 0);
  }

  function getHookSlot() {
    if (!currentInst) throw new Error("Hooks can only be called inside a React component.");
    var hooks = currentInst.hooks;
    var idx = hookIndex++;
    if (idx >= hooks.length) hooks.push(null);
    return { hooks: hooks, idx: idx };
  }

  function useState(initial) {
    var ref = getHookSlot();
    var slot = ref.hooks[ref.idx];
    if (!slot) {
      slot = {
        value: typeof initial === "function" ? initial() : initial,
        set: null
      };
      slot.set = function(action) {
        var next = typeof action === "function" ? action(slot.value) : action;
        if (!Object.is(slot.value, next)) {
          slot.value = next;
          scheduleRender();
        }
      };
      ref.hooks[ref.idx] = slot;
    }
    return [slot.value, slot.set];
  }

  function useReducer(reducer, initialArg, init) {
    var ref = getHookSlot();
    var slot = ref.hooks[ref.idx];
    if (!slot) {
      slot = {
        value: typeof init === "function" ? init(initialArg) : initialArg,
        reducer: reducer,
        dispatch: null
      };
      slot.dispatch = function(action) {
        var next = slot.reducer(slot.value, action);
        if (!Object.is(slot.value, next)) {
          slot.value = next;
          scheduleRender();
        }
      };
      ref.hooks[ref.idx] = slot;
    } else {
      slot.reducer = reducer;
    }
    return [slot.value, slot.dispatch];
  }

  function useRef(initial) {
    var ref = getHookSlot();
    if (!ref.hooks[ref.idx]) {
      ref.hooks[ref.idx] = { current: initial };
    }
    return ref.hooks[ref.idx];
  }

  function useMemo(factory, deps) {
    var ref = getHookSlot();
    var slot = ref.hooks[ref.idx];
    if (!slot || depsChanged(slot.deps, deps)) {
      slot = { value: factory(), deps: deps ? deps.slice() : null };
      ref.hooks[ref.idx] = slot;
    }
    return slot.value;
  }

  function useCallback(fn, deps) {
    return useMemo(function() { return fn; }, deps);
  }

  function useEffect(effect, deps) {
    var ref = getHookSlot();
    var slot = ref.hooks[ref.idx];
    if (!slot) {
      slot = { kind: "effect", effect: effect, deps: deps ? deps.slice() : null, cleanup: null, unmounted: false };
      ref.hooks[ref.idx] = slot;
      pendingEffects.push(slot);
    } else if (deps === undefined || depsChanged(slot.deps, deps)) {
      slot.effect = effect;
      slot.deps = deps ? deps.slice() : null;
      pendingEffects.push(slot);
    }
  }

  function useLayoutEffect(effect, deps) {
    var ref = getHookSlot();
    var slot = ref.hooks[ref.idx];
    if (!slot) {
      slot = { kind: "layout", effect: effect, deps: deps ? deps.slice() : null, cleanup: null, unmounted: false };
      ref.hooks[ref.idx] = slot;
      pendingLayoutEffects.push(slot);
    } else if (deps === undefined || depsChanged(slot.deps, deps)) {
      slot.effect = effect;
      slot.deps = deps ? deps.slice() : null;
      pendingLayoutEffects.push(slot);
    }
  }

  function useContext(ctx) {
    for (var i = contextStack.length - 1; i >= 0; i--) {
      if (contextStack[i].ctx === ctx) return contextStack[i].value;
    }
    return ctx ? ctx._defaultValue : undefined;
  }

  function useId() {
    var ref = getHookSlot();
    if (!ref.hooks[ref.idx]) {
      ref.hooks[ref.idx] = ":h" + (++idCounter) + ":";
    }
    return ref.hooks[ref.idx];
  }

  function useTransition() {
    return [false, function(fn) { fn(); }];
  }

  function useDeferredValue(val) {
    return val;
  }

  function applyRef(ref, value) {
    if (!ref) return;
    if (typeof ref === "function") ref(value);
    else if (typeof ref === "object") ref.current = value;
  }

  function mapEventName(prop, tag) {
    var raw = prop.slice(2);
    if (raw === "DoubleClick") return "dblclick";
    if (raw === "Change") {
      if (tag === "textarea") return "input";
      if (tag === "input") return "input";
      return "change";
    }
    return raw.toLowerCase();
  }

  function setEvent(dom, prop, handler, tag) {
    var evName = mapEventName(prop, tag);
    if (!dom.__ev) dom.__ev = {};
    var rec = dom.__ev[prop];
    if (!handler) {
      if (rec) {
        dom.removeEventListener(rec.evName, rec.wrap);
        if (rec.extra) dom.removeEventListener(rec.extra, rec.wrap);
        delete dom.__ev[prop];
      }
      return;
    }
    if (rec) {
      rec.fn = handler;
      return;
    }
    var entry = {
      evName: evName,
      extra: (prop === "onChange" && tag === "input") ? "change" : null,
      fn: handler,
      wrap: function(e) {
        if (entry.extra && e.type === "change") {
          var t = (dom.type || "").toLowerCase();
          if (t !== "checkbox" && t !== "radio" && t !== "file") return;
        }
        if (entry.extra && e.type === "input") {
          var t2 = (dom.type || "").toLowerCase();
          if (t2 === "checkbox" || t2 === "radio" || t2 === "file") return;
        }
        entry.fn(e);
      }
    };
    dom.__ev[prop] = entry;
    dom.addEventListener(evName, entry.wrap);
    if (entry.extra) dom.addEventListener(entry.extra, entry.wrap);
  }

  function applyStyle(dom, prev, next) {
    if (typeof next === "string") {
      dom.setAttribute("style", next);
      return;
    }
    if (typeof prev === "string") {
      dom.removeAttribute("style");
    } else if (prev && typeof prev === "object") {
      for (var k in prev) {
        if (!next || !(k in next)) {
          if (k.indexOf("--") === 0) dom.style.removeProperty(k);
          else dom.style[k] = "";
        }
      }
    }
    if (next && typeof next === "object") {
      for (var k2 in next) {
        var v = next[k2];
        if (v == null || v === false) {
          if (k2.indexOf("--") === 0) dom.style.removeProperty(k2);
          else dom.style[k2] = "";
        } else if (k2.indexOf("--") === 0) {
          dom.style.setProperty(k2, String(v));
        } else if (typeof v === "number" && !UNITLESS_CSS[k2]) {
          dom.style[k2] = v + "px";
        } else {
          dom.style[k2] = String(v);
        }
      }
    }
  }

  function setProp(dom, key, prev, next, isSvg, tag) {
    if (key === "children" || key === "key" || key === "ref") return;
    if (key === "dangerouslySetInnerHTML") {
      var html = next && next.__html != null ? String(next.__html) : "";
      if (dom.innerHTML !== html) dom.innerHTML = html;
      return;
    }
    if (key === "style") {
      applyStyle(dom, prev, next);
      return;
    }
    if (key.length > 2 && key[0] === "o" && key[1] === "n" && key[2] >= "A" && key[2] <= "Z") {
      setEvent(dom, key, typeof next === "function" ? next : null, tag);
      return;
    }
    if (key === "className" || key === "class") {
      if (next == null || next === false) dom.removeAttribute("class");
      else dom.setAttribute("class", String(next));
      return;
    }
    if (key === "htmlFor") {
      if (next == null) dom.removeAttribute("for");
      else dom.setAttribute("for", String(next));
      return;
    }
    if (!isSvg && (key === "value" || key === "defaultValue")) {
      if (key === "defaultValue" && prev !== undefined) return;
      var sVal = next == null ? "" : String(next);
      if (dom.value !== sVal) dom.value = sVal;
      return;
    }
    if (!isSvg && (key === "checked" || key === "defaultChecked")) {
      if (key === "defaultChecked" && prev !== undefined) return;
      dom.checked = !!next;
      return;
    }
    if (!isSvg && (key === "selected" || key === "disabled" || key === "readOnly" || key === "multiple" || key === "required" || key === "autoFocus" || key === "open")) {
      dom[key] = !!next;
      if (next) dom.setAttribute(key.toLowerCase(), "");
      else dom.removeAttribute(key.toLowerCase());
      return;
    }
    var attr = isSvg ? (SVG_ATTR_MAP[key] || key) : key.toLowerCase();
    if (next == null || next === false) {
      dom.removeAttribute(attr);
    } else if (next === true) {
      dom.setAttribute(attr, "");
    } else {
      dom.setAttribute(attr, String(next));
    }
  }

  function patchProps(dom, prevProps, nextProps, isSvg, tag) {
    prevProps = prevProps || {};
    nextProps = nextProps || {};
    for (var k in prevProps) {
      if (!(k in nextProps)) setProp(dom, k, prevProps[k], null, isSvg, tag);
    }
    for (var k2 in nextProps) {
      if (!Object.is(prevProps[k2], nextProps[k2]) || k2 === "value" || k2 === "checked") {
        setProp(dom, k2, prevProps[k2], nextProps[k2], isSvg, tag);
      }
    }
  }

  function collectDomNodes(inst, out) {
    if (!inst) return;
    if (inst.dom) {
      out.push(inst.dom);
      return;
    }
    if (inst.children) {
      for (var i = 0; i < inst.children.length; i++) {
        collectDomNodes(inst.children[i], out);
      }
    }
  }

  function firstDomNode(inst) {
    if (!inst) return null;
    if (inst.dom) return inst.dom;
    if (inst.children) {
      for (var i = 0; i < inst.children.length; i++) {
        var d = firstDomNode(inst.children[i]);
        if (d) return d;
      }
    }
    return null;
  }

  function placeInstBefore(inst, parentDom, anchor) {
    var nodes = [];
    collectDomNodes(inst, nodes);
    for (var i = 0; i < nodes.length; i++) {
      var node = nodes[i];
      if (node.parentNode !== parentDom || node.nextSibling !== anchor) {
        parentDom.insertBefore(node, anchor);
      }
    }
  }

  function unmountInst(inst) {
    if (!inst) return;
    if (inst.hooks) {
      for (var i = 0; i < inst.hooks.length; i++) {
        var h = inst.hooks[i];
        if (h && (h.kind === "effect" || h.kind === "layout")) {
          h.unmounted = true;
          if (typeof h.cleanup === "function") {
            try { h.cleanup(); } catch (e) {}
            h.cleanup = null;
          }
        }
      }
    }
    if (inst.compInst && typeof inst.compInst.componentWillUnmount === "function") {
      try { inst.compInst.componentWillUnmount(); } catch (e) {}
    }
    if (inst.children) {
      for (var j = 0; j < inst.children.length; j++) {
        unmountInst(inst.children[j]);
      }
    }
    if (inst.vnode && inst.vnode.ref) {
      applyRef(inst.vnode.ref, null);
    }
    if (inst.dom && inst.dom.parentNode) {
      inst.dom.parentNode.removeChild(inst.dom);
    }
  }

  function canReuse(oldInst, newVnode) {
    return !!(oldInst && oldInst.vnode.type === newVnode.type && oldInst.vnode.key === newVnode.key);
  }

  function reconcileChildren(parentInst, newVnodes, parentDom, isSvg, afterAnchor) {
    var oldChildren = parentInst.children || [];
    var keyed = Object.create(null);
    var unkeyed = [];
    for (var i = 0; i < oldChildren.length; i++) {
      var oi = oldChildren[i];
      if (oi.vnode.key !== null) keyed[oi.vnode.key] = oi;
      else unkeyed.push(oi);
    }

    var matched = new Array(newVnodes.length);
    var used = [];
    var unkeyedIdx = 0;

    for (var j = 0; j < newVnodes.length; j++) {
      var nv = newVnodes[j];
      var match = null;
      if (nv.key !== null) {
        if (keyed[nv.key] && keyed[nv.key].vnode.type === nv.type) {
          match = keyed[nv.key];
          delete keyed[nv.key];
        }
      } else {
        while (unkeyedIdx < unkeyed.length) {
          var cand = unkeyed[unkeyedIdx++];
          if (cand.vnode.type === nv.type) {
            match = cand;
            break;
          } else {
            unmountInst(cand);
          }
        }
      }
      matched[j] = match;
      if (match) used.push(match);
    }

    // Unmount leftover old keyed and unkeyed instances
    for (var k in keyed) unmountInst(keyed[k]);
    while (unkeyedIdx < unkeyed.length) unmountInst(unkeyed[unkeyedIdx++]);

    var nextChildren = new Array(newVnodes.length);
    for (var m = 0; m < newVnodes.length; m++) {
      nextChildren[m] = reconcileOne(matched[m], newVnodes[m], parentDom, isSvg, afterAnchor);
    }

    // Ensure exact DOM order using backwards anchor pass (preserves focus on unchanged nodes)
    var anchor = afterAnchor;
    for (var p = nextChildren.length - 1; p >= 0; p--) {
      placeInstBefore(nextChildren[p], parentDom, anchor);
      var first = firstDomNode(nextChildren[p]);
      if (first) anchor = first;
    }

    parentInst.children = nextChildren;
  }

  function reconcileOne(oldInst, vnode, parentDom, isSvg, anchor) {
    if (oldInst && !canReuse(oldInst, vnode)) {
      unmountInst(oldInst);
      oldInst = null;
    }

    var type = vnode.type;

    if (type === TEXT_TYPE) {
      if (oldInst) {
        if (oldInst.dom.nodeValue !== vnode.props.nodeValue) {
          oldInst.dom.nodeValue = vnode.props.nodeValue;
        }
        oldInst.vnode = vnode;
        return oldInst;
      }
      var textDom = document.createTextNode(vnode.props.nodeValue);
      parentDom.insertBefore(textDom, anchor);
      return { vnode: vnode, dom: textDom, children: [] };
    }

    if (typeof type === "string") {
      var nextSvg = type === "svg" ? true : (type === "foreignObject" ? false : isSvg);
      var dom;
      var inst;
      if (oldInst) {
        inst = oldInst;
        dom = inst.dom;
        if (inst.vnode.ref !== vnode.ref) {
          applyRef(inst.vnode.ref, null);
          applyRef(vnode.ref, dom);
        }
        patchProps(dom, inst.vnode.props, vnode.props, nextSvg, type);
        inst.vnode = vnode;
      } else {
        dom = nextSvg
          ? document.createElementNS(SVG_NS, type)
          : document.createElement(type);
        patchProps(dom, null, vnode.props, nextSvg, type);
        parentDom.insertBefore(dom, anchor);
        inst = { vnode: vnode, dom: dom, children: [] };
        applyRef(vnode.ref, dom);
      }
      reconcileChildren(inst, vnode.children, dom, nextSvg, null);
      // Re-sync select value after options mount
      if (type === "select" && vnode.props.value != null) {
        dom.value = String(vnode.props.value);
      }
      return inst;
    }

    if (type === Fragment) {
      var fragInst = oldInst || { vnode: vnode, dom: null, children: [] };
      fragInst.vnode = vnode;
      reconcileChildren(fragInst, vnode.children, parentDom, isSvg, anchor);
      return fragInst;
    }

    if (type && type.$$ctxProvider) {
      var provInst = oldInst || { vnode: vnode, dom: null, children: [] };
      provInst.vnode = vnode;
      contextStack.push({ ctx: type.$$ctx, value: vnode.props.value });
      try {
        reconcileChildren(provInst, vnode.children, parentDom, isSvg, anchor);
      } finally {
        contextStack.pop();
      }
      return provInst;
    }

    if (type && type.$$memo) {
      if (oldInst && type.compare(oldInst.vnode.props, vnode.props)) {
        return oldInst;
      }
      var unwrapped = Object.assign({}, vnode, { type: type.type });
      var innerInst = oldInst ? Object.assign(oldInst, { vnode: Object.assign({}, oldInst.vnode, { type: type.type }) }) : null;
      var resInst = reconcileOne(innerInst, unwrapped, parentDom, isSvg, anchor);
      resInst.vnode = vnode;
      return resInst;
    }

    if (type && type.$$forwardRef) {
      var fInst = oldInst || { vnode: vnode, dom: null, children: [], hooks: [] };
      fInst.vnode = vnode;
      var prevInst = currentInst;
      var prevIdx = hookIndex;
      currentInst = fInst;
      hookIndex = 0;
      var renderedF;
      try {
        renderedF = type.render(vnode.props, vnode.ref);
      } finally {
        currentInst = prevInst;
        hookIndex = prevIdx;
      }
      var fKids = flattenChildren([renderedF], []);
      reconcileChildren(fInst, fKids, parentDom, isSvg, anchor);
      return fInst;
    }

    if (typeof type === "function" && type.prototype && type.prototype.isReactComponent) {
      var cInst = oldInst || { vnode: vnode, dom: null, children: [], compInst: null };
      var isMount = !cInst.compInst;
      if (isMount) {
        cInst.compInst = new type(vnode.props);
      } else {
        cInst.compInst.props = vnode.props;
      }
      cInst.vnode = vnode;
      var renderedC = cInst.compInst.render();
      var cKids = flattenChildren([renderedC], []);
      reconcileChildren(cInst, cKids, parentDom, isSvg, anchor);
      if (isMount && typeof cInst.compInst.componentDidMount === "function") {
        pendingEffects.push({
          kind: "effect",
          effect: function() { cInst.compInst.componentDidMount(); },
          cleanup: null,
          unmounted: false
        });
      }
      return cInst;
    }

    if (typeof type === "function") {
      var fnInst = oldInst || { vnode: vnode, dom: null, children: [], hooks: [] };
      fnInst.vnode = vnode;
      var prevI = currentInst;
      var prevH = hookIndex;
      currentInst = fnInst;
      hookIndex = 0;
      var rendered;
      try {
        rendered = type(vnode.props);
      } finally {
        currentInst = prevI;
        hookIndex = prevH;
      }
      var kids = flattenChildren([rendered], []);
      reconcileChildren(fnInst, kids, parentDom, isSvg, anchor);
      return fnInst;
    }

    // Fallback for unknown object component
    var emptyInst = oldInst || { vnode: vnode, dom: null, children: [] };
    emptyInst.vnode = vnode;
    reconcileChildren(emptyInst, vnode.children, parentDom, isSvg, anchor);
    return emptyInst;
  }

  function renderError(container, err) {
    if (!container) return;
    container.textContent = "";
    var box = document.createElement("div");
    box.className = "hb-error-box";
    var heading = document.createElement("div");
    heading.className = "hb-error-title";
    heading.textContent = "Unable to render React artifact";
    var pre = document.createElement("pre");
    pre.className = "hb-error-msg";
    pre.textContent = err && err.stack ? String(err.stack) : String(err);
    box.appendChild(heading);
    box.appendChild(pre);
    container.appendChild(box);
  }

  function mount(ComponentFn, container) {
    if (!container) return;
    rootEntry = ComponentFn;
    rootContainer = container;
    container.textContent = "";
    rootInst = null;
    flushRender();
  }

  function createRoot(container) {
    return {
      render: function(vnode) {
        if (typeof vnode === "function") {
          mount(vnode, container);
        } else {
          mount(function() { return vnode; }, container);
        }
      },
      unmount: function() {
        unmountInst(rootInst);
        rootInst = null;
      }
    };
  }

  var ReactObj = {
    createElement: createElement,
    cloneElement: cloneElement,
    isValidElement: isValidElement,
    Fragment: Fragment,
    StrictMode: Fragment,
    Suspense: function(props) { return createElement(Fragment, null, props.children); },
    Children: Children,
    Component: Component,
    PureComponent: Component,
    memo: memo,
    forwardRef: forwardRef,
    createContext: createContext,
    useState: useState,
    useReducer: useReducer,
    useRef: useRef,
    useMemo: useMemo,
    useCallback: useCallback,
    useEffect: useEffect,
    useLayoutEffect: useLayoutEffect,
    useContext: useContext,
    useId: useId,
    useTransition: useTransition,
    useDeferredValue: useDeferredValue,
    createRoot: createRoot,
    render: function(vnode, container) { createRoot(container).render(vnode); }
  };
  ReactObj.default = ReactObj;

  // Crisp inline SVG icon set for lucide-react
  var LUCIDE_PATHS = {
    Play: [["polygon", { points: "6 3 20 12 6 21 6 3" }]],
    Pause: [["rect", { x: "6", y: "4", width: "4", height: "16" }], ["rect", { x: "14", y: "4", width: "4", height: "16" }]],
    Square: [["rect", { x: "4", y: "4", width: "16", height: "16", rx: "2" }]],
    RotateCcw: [["path", { d: "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" }], ["path", { d: "M3 3v5h5" }]],
    RefreshCw: [["path", { d: "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" }], ["path", { d: "M21 3v5h-5" }], ["path", { d: "M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" }], ["path", { d: "M8 16H3v5" }]],
    Plus: [["path", { d: "M5 12h14" }], ["path", { d: "M12 5v14" }]],
    Minus: [["path", { d: "M5 12h14" }]],
    X: [["path", { d: "M18 6 6 18" }], ["path", { d: "m6 6 12 12" }]],
    Check: [["path", { d: "M20 6 9 17l-5-5" }]],
    CheckCircle: [["path", { d: "M22 11.08V12a10 10 0 1 1-5.93-9.14" }], ["path", { d: "m9 11 3 3L22 4" }]],
    CheckCircle2: [["circle", { cx: "12", cy: "12", r: "10" }], ["path", { d: "m9 12 2 2 4-4" }]],
    XCircle: [["circle", { cx: "12", cy: "12", r: "10" }], ["path", { d: "m15 9-6 6" }], ["path", { d: "m9 9 6 6" }]],
    ChevronLeft: [["path", { d: "m15 18-6-6 6-6" }]],
    ChevronRight: [["path", { d: "m9 18 6-6-6-6" }]],
    ChevronUp: [["path", { d: "m18 15-6-6-6 6" }]],
    ChevronDown: [["path", { d: "m6 9 6 6 6-6" }]],
    ArrowLeft: [["path", { d: "m12 19-7-7 7-7" }], ["path", { d: "M19 12H5" }]],
    ArrowRight: [["path", { d: "M5 12h14" }], ["path", { d: "m12 5 7 7-7 7" }]],
    ArrowUp: [["path", { d: "m5 12 7-7 7 7" }], ["path", { d: "M12 19V5" }]],
    ArrowDown: [["path", { d: "M12 5v14" }], ["path", { d: "m19 12-7 7-7-7" }]],
    Search: [["circle", { cx: "11", cy: "11", r: "8" }], ["path", { d: "m21 21-4.3-4.3" }]],
    Settings: [["circle", { cx: "12", cy: "12", r: "3" }], ["path", { d: "M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" }]],
    Info: [["circle", { cx: "12", cy: "12", r: "10" }], ["path", { d: "M12 16v-4" }], ["path", { d: "M12 8h.01" }]],
    AlertCircle: [["circle", { cx: "12", cy: "12", r: "10" }], ["line", { x1: "12", y1: "8", x2: "12", y2: "12" }], ["line", { x1: "12", y1: "16", x2: "12.01", y2: "16" }]],
    AlertTriangle: [["path", { d: "m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z" }], ["path", { d: "M12 9v4" }], ["path", { d: "M12 17h.01" }]],
    HelpCircle: [["circle", { cx: "12", cy: "12", r: "10" }], ["path", { d: "M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3" }], ["path", { d: "M12 17h.01" }]],
    Trash2: [["path", { d: "M3 6h18" }], ["path", { d: "M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6" }], ["path", { d: "M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2" }]],
    Copy: [["rect", { width: "14", height: "14", x: "8", y: "8", rx: "2", ry: "2" }], ["path", { d: "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" }]],
    Download: [["path", { d: "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" }], ["polyline", { points: "7 10 12 15 17 10" }], ["line", { x1: "12", y1: "15", x2: "12", y2: "3" }]],
    Eye: [["path", { d: "M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7Z" }], ["circle", { cx: "12", cy: "12", r: "3" }]],
    EyeOff: [["path", { d: "M9.88 9.88a3 3 0 1 0 4.24 4.24" }], ["path", { d: "M2 12s3-7 10-7a9.77 9.77 0 0 1 5 1.4" }], ["line", { x1: "2", y1: "2", x2: "22", y2: "22" }]],
    Sun: [["circle", { cx: "12", cy: "12", r: "4" }], ["path", { d: "M12 2v2" }], ["path", { d: "M12 20v2" }], ["path", { d: "m4.93 4.93 1.41 1.41" }], ["path", { d: "m17.66 17.66 1.41 1.41" }], ["path", { d: "M2 12h2" }], ["path", { d: "M20 12h2" }], ["path", { d: "m6.34 17.66-1.41 1.41" }], ["path", { d: "m19.07 4.93-1.41 1.41" }]],
    Moon: [["path", { d: "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" }]],
    Star: [["polygon", { points: "12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" }]],
    Heart: [["path", { d: "M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" }]],
    Zap: [["polygon", { points: "13 2 3 14 12 14 11 22 21 10 12 10 13 2" }]],
    Sparkles: [["path", { d: "m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3L12 3Z" }]],
    Clock: [["circle", { cx: "12", cy: "12", r: "10" }], ["polyline", { points: "12 6 12 12 16 14" }]],
    BookOpen: [["path", { d: "M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z" }], ["path", { d: "M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z" }]],
    Code: [["polyline", { points: "16 18 22 12 16 6" }], ["polyline", { points: "8 6 2 12 8 18" }]],
    Layers: [["polygon", { points: "12 2 2 7 12 12 22 7 12 2" }], ["polyline", { points: "2 17 12 22 22 17" }], ["polyline", { points: "2 12 12 17 22 12" }]],
    Sliders: [["line", { x1: "4", y1: "21", x2: "4", y2: "14" }], ["line", { x1: "4", y1: "10", x2: "4", y2: "3" }], ["line", { x1: "12", y1: "21", x2: "12", y2: "12" }], ["line", { x1: "12", y1: "8", x2: "12", y2: "3" }], ["line", { x1: "20", y1: "21", x2: "20", y2: "16" }], ["line", { x1: "20", y1: "12", x2: "20", y2: "3" }]],
    Menu: [["line", { x1: "4", y1: "12", x2: "20", y2: "12" }], ["line", { x1: "4", y1: "6", x2: "20", y2: "6" }], ["line", { x1: "4", y1: "18", x2: "20", y2: "18" }]]
  };

  function makeLucideIcon(name) {
    var shapes = LUCIDE_PATHS[name] || [["circle", { cx: "12", cy: "12", r: "8" }]];
    return function LucideIcon(props) {
      props = props || {};
      var size = props.size || 20;
      var svgProps = Object.assign({
        xmlns: SVG_NS,
        width: size,
        height: size,
        viewBox: "0 0 24 24",
        fill: props.fill || "none",
        stroke: props.color || "currentColor",
        strokeWidth: props.strokeWidth || 2,
        strokeLinecap: "round",
        strokeLinejoin: "round",
        "aria-hidden": "true"
      }, props);
      delete svgProps.size;
      delete svgProps.color;
      delete svgProps.children;
      var kids = shapes.map(function(s) { return createElement(s[0], s[1]); });
      return createElement.apply(null, ["svg", svgProps].concat(kids));
    };
  }

  var lucideCache = Object.create(null);
  var lucideProxy = new Proxy(lucideCache, {
    get: function(target, prop) {
      if (typeof prop !== "string") return undefined;
      if (!target[prop]) target[prop] = makeLucideIcon(prop);
      return target[prop];
    }
  });

  var HTML_STUB_TAGS = {
    div: 1, span: 1, p: 1, section: 1, article: 1, main: 1, header: 1,
    footer: 1, nav: 1, aside: 1, ul: 1, ol: 1, li: 1, button: 1, a: 1,
    img: 1, input: 1, form: 1, label: 1, h1: 1, h2: 1, h3: 1, h4: 1,
    svg: 1, g: 1, path: 1, circle: 1, rect: 1, line: 1
  };

  function makeStub(pkgName, symbolName) {
    var fn = function StubComponent(props) {
      props = props || {};
      if (symbolName && HTML_STUB_TAGS[symbolName]) {
        var clean = {};
        if (props.className) clean.className = props.className;
        if (props.style) clean.style = props.style;
        if (props.onClick) clean.onClick = props.onClick;
        if (props.id) clean.id = props.id;
        return createElement(symbolName, clean, props.children);
      }
      if (props.children !== undefined) {
        return createElement("div", { className: props.className || "hb-stub", style: props.style }, props.children);
      }
      return createElement("span", {
        className: "hb-stub-empty",
        title: (pkgName || "package") + (symbolName ? "." + symbolName : "") + " (offline fallback)"
      });
    };
    return new Proxy(fn, {
      get: function(target, prop) {
        if (prop === "prototype" || prop === "name" || prop === "length" || prop === "default") {
          return prop === "default" ? target : target[prop];
        }
        if (typeof prop !== "string") return undefined;
        return makeStub(pkgName, prop);
      }
    });
  }

  window.__HerbariumReact = ReactObj;
  window.__HerbariumLucide = lucideProxy;
  window.__HerbariumStub = function(pkg) { return makeStub(pkg, ""); };
  window.__HerbariumMount = mount;
  window.__HerbariumRenderError = renderError;
})();"##;

/* ------------------------------------------- Built-in Utility CSS */

const REACT_CSS: &str = r##":root {
  --bg: #ffffff;
  --fg: #1f2328;
  --muted: #656d76;
  --surface: #f6f8fa;
  --border: #d0d7de;
  --accent: #2563eb;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #0d1117;
    --fg: #e6edf3;
    --muted: #8b949e;
    --surface: #161b22;
    --border: #30363d;
    --accent: #3b82f6;
  }
}
*, *::before, *::after { box-sizing: border-box; }
html { color-scheme: light dark; }
body {
  margin: 0;
  background: var(--bg);
  color: var(--fg);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  line-height: 1.5;
  -webkit-font-smoothing: antialiased;
}
button, input, select, textarea { font: inherit; color: inherit; }
button { cursor: pointer; }
img, svg { max-width: 100%; }
.hb-error-box {
  max-width: 42rem; margin: 2rem auto; padding: 1.25rem;
  border: 1px solid #ef4444; border-radius: 0.75rem;
  background: rgba(239, 68, 68, 0.08); color: var(--fg);
}
.hb-error-title { font-weight: 600; margin-bottom: 0.5rem; color: #ef4444; }
.hb-error-msg {
  margin: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.85rem; white-space: pre-wrap; word-break: break-word;
}
/* Display & Positioning */
.block { display: block; }
.inline-block { display: inline-block; }
.inline { display: inline; }
.flex { display: flex; }
.inline-flex { display: inline-flex; }
.grid { display: grid; }
.inline-grid { display: inline-grid; }
.hidden { display: none; }
.relative { position: relative; }
.absolute { position: absolute; }
.fixed { position: fixed; }
.sticky { position: sticky; }
.inset-0 { inset: 0; }
.top-0 { top: 0; } .right-0 { right: 0; } .bottom-0 { bottom: 0; } .left-0 { left: 0; }
.overflow-hidden { overflow: hidden; }
.overflow-auto { overflow: auto; }
.overflow-x-auto { overflow-x: auto; }
.overflow-y-auto { overflow-y: auto; }
/* Flex & Grid */
.flex-row { flex-direction: row; }
.flex-col { flex-direction: column; }
.flex-wrap { flex-wrap: wrap; }
.flex-1 { flex: 1 1 0%; }
.flex-auto { flex: 1 1 auto; }
.flex-none { flex: none; }
.shrink-0 { flex-shrink: 0; }
.grow { flex-grow: 1; }
.items-start { align-items: flex-start; }
.items-center { align-items: center; }
.items-end { align-items: flex-end; }
.items-stretch { align-items: stretch; }
.items-baseline { align-items: baseline; }
.justify-start { justify-content: flex-start; }
.justify-center { justify-content: center; }
.justify-end { justify-content: flex-end; }
.justify-between { justify-content: space-between; }
.justify-around { justify-content: space-around; }
.justify-evenly { justify-content: space-evenly; }
.grid-cols-1 { grid-template-columns: repeat(1, minmax(0, 1fr)); }
.grid-cols-2 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
.grid-cols-3 { grid-template-columns: repeat(3, minmax(0, 1fr)); }
.grid-cols-4 { grid-template-columns: repeat(4, minmax(0, 1fr)); }
.grid-cols-5 { grid-template-columns: repeat(5, minmax(0, 1fr)); }
.grid-cols-6 { grid-template-columns: repeat(6, minmax(0, 1fr)); }
.col-span-2 { grid-column: span 2 / span 2; }
.col-span-3 { grid-column: span 3 / span 3; }
.col-span-4 { grid-column: span 4 / span 4; }
.gap-1 { gap: 0.25rem; } .gap-1\.5 { gap: 0.375rem; } .gap-2 { gap: 0.5rem; }
.gap-3 { gap: 0.75rem; } .gap-4 { gap: 1rem; } .gap-5 { gap: 1.25rem; }
.gap-6 { gap: 1.5rem; } .gap-8 { gap: 2rem; }
.space-y-1 > * + * { margin-top: 0.25rem; }
.space-y-2 > * + * { margin-top: 0.5rem; }
.space-y-3 > * + * { margin-top: 0.75rem; }
.space-y-4 > * + * { margin-top: 1rem; }
.space-y-6 > * + * { margin-top: 1.5rem; }
.space-x-2 > * + * { margin-left: 0.5rem; }
.space-x-3 > * + * { margin-left: 0.75rem; }
.space-x-4 > * + * { margin-left: 1rem; }
/* Sizing */
.w-full { width: 100%; } .w-auto { width: auto; } .w-fit { width: fit-content; }
.w-1\/2 { width: 50%; } .w-1\/3 { width: 33.3333%; } .w-2\/3 { width: 66.6667%; }
.w-3 { width: 0.75rem; } .w-4 { width: 1rem; } .w-5 { width: 1.25rem; }
.w-6 { width: 1.5rem; } .w-8 { width: 2rem; } .w-10 { width: 2.5rem; }
.w-12 { width: 3rem; } .w-16 { width: 4rem; } .w-24 { width: 6rem; }
.w-32 { width: 8rem; } .w-48 { width: 12rem; } .w-64 { width: 16rem; }
.h-full { height: 100%; } .h-screen { height: 100vh; } .min-h-screen { min-height: 100vh; }
.h-2 { height: 0.5rem; } .h-3 { height: 0.75rem; } .h-4 { height: 1rem; }
.h-5 { height: 1.25rem; } .h-6 { height: 1.5rem; } .h-8 { height: 2rem; }
.h-10 { height: 2.5rem; } .h-12 { height: 3rem; } .h-16 { height: 4rem; }
.h-32 { height: 8rem; } .h-48 { height: 12rem; } .h-64 { height: 16rem; }
.max-w-xs { max-width: 20rem; } .max-w-sm { max-width: 24rem; }
.max-w-md { max-width: 28rem; } .max-w-lg { max-width: 32rem; }
.max-w-xl { max-width: 36rem; } .max-w-2xl { max-width: 42rem; }
.max-w-3xl { max-width: 48rem; } .max-w-4xl { max-width: 56rem; }
.max-w-5xl { max-width: 64rem; } .max-w-6xl { max-width: 72rem; }
.max-w-full { max-width: 100%; }
/* Spacing */
.p-0 { padding: 0; } .p-1 { padding: 0.25rem; } .p-2 { padding: 0.5rem; }
.p-3 { padding: 0.75rem; } .p-4 { padding: 1rem; } .p-5 { padding: 1.25rem; }
.p-6 { padding: 1.5rem; } .p-8 { padding: 2rem; } .p-10 { padding: 2.5rem; }
.px-1 { padding-left: 0.25rem; padding-right: 0.25rem; }
.px-2 { padding-left: 0.5rem; padding-right: 0.5rem; }
.px-3 { padding-left: 0.75rem; padding-right: 0.75rem; }
.px-4 { padding-left: 1rem; padding-right: 1rem; }
.px-5 { padding-left: 1.25rem; padding-right: 1.25rem; }
.px-6 { padding-left: 1.5rem; padding-right: 1.5rem; }
.px-8 { padding-left: 2rem; padding-right: 2rem; }
.py-0\.5 { padding-top: 0.125rem; padding-bottom: 0.125rem; }
.py-1 { padding-top: 0.25rem; padding-bottom: 0.25rem; }
.py-1\.5 { padding-top: 0.375rem; padding-bottom: 0.375rem; }
.py-2 { padding-top: 0.5rem; padding-bottom: 0.5rem; }
.py-3 { padding-top: 0.75rem; padding-bottom: 0.75rem; }
.py-4 { padding-top: 1rem; padding-bottom: 1rem; }
.py-6 { padding-top: 1.5rem; padding-bottom: 1.5rem; }
.py-8 { padding-top: 2rem; padding-bottom: 2rem; }
.pt-2 { padding-top: 0.5rem; } .pt-4 { padding-top: 1rem; } .pt-6 { padding-top: 1.5rem; }
.pb-2 { padding-bottom: 0.5rem; } .pb-4 { padding-bottom: 1rem; } .pb-6 { padding-bottom: 1.5rem; }
.m-0 { margin: 0; } .m-2 { margin: 0.5rem; } .m-4 { margin: 1rem; }
.mx-auto { margin-left: auto; margin-right: auto; }
.my-2 { margin-top: 0.5rem; margin-bottom: 0.5rem; }
.my-4 { margin-top: 1rem; margin-bottom: 1rem; }
.my-6 { margin-top: 1.5rem; margin-bottom: 1.5rem; }
.mt-1 { margin-top: 0.25rem; } .mt-2 { margin-top: 0.5rem; } .mt-3 { margin-top: 0.75rem; }
.mt-4 { margin-top: 1rem; } .mt-6 { margin-top: 1.5rem; } .mt-8 { margin-top: 2rem; }
.mb-1 { margin-bottom: 0.25rem; } .mb-2 { margin-bottom: 0.5rem; } .mb-3 { margin-bottom: 0.75rem; }
.mb-4 { margin-bottom: 1rem; } .mb-6 { margin-bottom: 1.5rem; } .mb-8 { margin-bottom: 2rem; }
.ml-2 { margin-left: 0.5rem; } .mr-2 { margin-right: 0.5rem; } .ml-auto { margin-left: auto; }
/* Typography */
.text-xs { font-size: 0.75rem; line-height: 1rem; }
.text-sm { font-size: 0.875rem; line-height: 1.25rem; }
.text-base { font-size: 1rem; line-height: 1.5rem; }
.text-lg { font-size: 1.125rem; line-height: 1.75rem; }
.text-xl { font-size: 1.25rem; line-height: 1.75rem; }
.text-2xl { font-size: 1.5rem; line-height: 2rem; }
.text-3xl { font-size: 1.875rem; line-height: 2.25rem; }
.text-4xl { font-size: 2.25rem; line-height: 2.5rem; }
.font-normal { font-weight: 400; } .font-medium { font-weight: 500; }
.font-semibold { font-weight: 600; } .font-bold { font-weight: 700; }
.font-mono { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }
.font-serif { font-family: Georgia, Cambria, "Times New Roman", serif; }
.leading-tight { line-height: 1.25; } .leading-relaxed { line-height: 1.625; }
.tracking-tight { letter-spacing: -0.025em; } .tracking-wide { letter-spacing: 0.025em; }
.tracking-wider { letter-spacing: 0.05em; }
.uppercase { text-transform: uppercase; } .capitalize { text-transform: capitalize; }
.italic { font-style: italic; } .underline { text-decoration: underline; }
.line-through { text-decoration: line-through; }
.text-left { text-align: left; } .text-center { text-align: center; } .text-right { text-align: right; }
.truncate { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.whitespace-nowrap { white-space: nowrap; } .whitespace-pre-wrap { white-space: pre-wrap; }
.tabular-nums { font-variant-numeric: tabular-nums; }
/* Borders & Radius */
.border { border: 1px solid var(--border); }
.border-0 { border-width: 0; }
.border-2 { border: 2px solid var(--border); }
.border-t { border-top: 1px solid var(--border); }
.border-b { border-bottom: 1px solid var(--border); }
.border-l { border-left: 1px solid var(--border); }
.border-r { border-right: 1px solid var(--border); }
.rounded { border-radius: 0.25rem; } .rounded-sm { border-radius: 0.125rem; }
.rounded-md { border-radius: 0.375rem; } .rounded-lg { border-radius: 0.5rem; }
.rounded-xl { border-radius: 0.75rem; } .rounded-2xl { border-radius: 1rem; }
.rounded-full { border-radius: 9999px; }
/* Shadows & Effects */
.shadow-sm { box-shadow: 0 1px 2px rgba(0,0,0,0.06); }
.shadow { box-shadow: 0 1px 3px rgba(0,0,0,0.1), 0 1px 2px rgba(0,0,0,0.06); }
.shadow-md { box-shadow: 0 4px 6px -1px rgba(0,0,0,0.1), 0 2px 4px -2px rgba(0,0,0,0.08); }
.shadow-lg { box-shadow: 0 10px 15px -3px rgba(0,0,0,0.12), 0 4px 6px -4px rgba(0,0,0,0.08); }
.opacity-0 { opacity: 0; } .opacity-50 { opacity: 0.5; } .opacity-75 { opacity: 0.75; } .opacity-100 { opacity: 1; }
.transition, .transition-all, .transition-colors { transition: all 150ms ease; }
.cursor-pointer { cursor: pointer; } .cursor-not-allowed { cursor: not-allowed; }
.select-none { user-select: none; } .pointer-events-none { pointer-events: none; }
/* Palette: neutrals & accents */
.bg-white { background-color: #ffffff; color: #111827; }
.bg-black { background-color: #000000; color: #ffffff; }
.bg-transparent { background-color: transparent; }
.bg-slate-50, .bg-gray-50, .bg-zinc-50, .bg-neutral-50 { background-color: #f8fafc; color: #0f172a; }
.bg-slate-100, .bg-gray-100, .bg-zinc-100, .bg-neutral-100 { background-color: #f1f5f9; color: #0f172a; }
.bg-slate-200, .bg-gray-200, .bg-zinc-200, .bg-neutral-200 { background-color: #e2e8f0; color: #0f172a; }
.bg-slate-800, .bg-gray-800, .bg-zinc-800, .bg-neutral-800 { background-color: #1e293b; color: #f8fafc; }
.bg-slate-900, .bg-gray-900, .bg-zinc-900, .bg-neutral-900 { background-color: #0f172a; color: #f8fafc; }
.bg-slate-950, .bg-gray-950, .bg-zinc-950 { background-color: #020617; color: #f8fafc; }
.bg-blue-50 { background-color: #eff6ff; color: #1e3a8a; }
.bg-blue-100 { background-color: #dbeafe; color: #1e3a8a; }
.bg-blue-500 { background-color: #3b82f6; color: #ffffff; }
.bg-blue-600 { background-color: #2563eb; color: #ffffff; }
.bg-indigo-50 { background-color: #eef2ff; color: #312e81; }
.bg-indigo-500 { background-color: #6366f1; color: #ffffff; }
.bg-indigo-600 { background-color: #4f46e5; color: #ffffff; }
.bg-emerald-50, .bg-green-50 { background-color: #ecfdf5; color: #064e3b; }
.bg-emerald-100, .bg-green-100 { background-color: #d1fae5; color: #065f46; }
.bg-emerald-500, .bg-green-500 { background-color: #10b981; color: #ffffff; }
.bg-emerald-600, .bg-green-600 { background-color: #059669; color: #ffffff; }
.bg-amber-50, .bg-yellow-50 { background-color: #fffbeb; color: #78350f; }
.bg-amber-100, .bg-yellow-100 { background-color: #fef3c7; color: #78350f; }
.bg-amber-500, .bg-yellow-500 { background-color: #f59e0b; color: #ffffff; }
.bg-red-50, .bg-rose-50 { background-color: #fef2f2; color: #7f1d1d; }
.bg-red-100, .bg-rose-100 { background-color: #fee2e2; color: #991b1b; }
.bg-red-500, .bg-rose-500 { background-color: #ef4444; color: #ffffff; }
.bg-red-600, .bg-rose-600 { background-color: #dc2626; color: #ffffff; }
.bg-purple-50, .bg-violet-50 { background-color: #faf5ff; color: #4c1d95; }
.bg-purple-600, .bg-violet-600 { background-color: #7c3aed; color: #ffffff; }
.text-white { color: #ffffff; } .text-black { color: #000000; }
.text-slate-400, .text-gray-400, .text-zinc-400 { color: #94a3b8; }
.text-slate-500, .text-gray-500, .text-zinc-500 { color: #64748b; }
.text-slate-600, .text-gray-600, .text-zinc-600 { color: #475569; }
.text-slate-700, .text-gray-700, .text-zinc-700 { color: #334155; }
.text-slate-800, .text-gray-800, .text-zinc-800 { color: #1e293b; }
.text-slate-900, .text-gray-900, .text-zinc-900 { color: #0f172a; }
.text-blue-500, .text-blue-600 { color: #2563eb; }
.text-indigo-500, .text-indigo-600 { color: #4f46e5; }
.text-emerald-600, .text-green-600 { color: #059669; }
.text-amber-600, .text-yellow-600 { color: #d97706; }
.text-red-500, .text-red-600, .text-rose-600 { color: #dc2626; }
.text-purple-600, .text-violet-600 { color: #7c3aed; }
.border-slate-200, .border-gray-200, .border-zinc-200 { border-color: #e2e8f0; }
.border-slate-300, .border-gray-300, .border-zinc-300 { border-color: #cbd5e1; }
.border-slate-700, .border-gray-700, .border-zinc-700 { border-color: #334155; }
.border-blue-500 { border-color: #3b82f6; }
.border-emerald-500, .border-green-500 { border-color: #10b981; }
.border-red-500 { border-color: #ef4444; }
@media (min-width: 768px) {
  .md\:grid-cols-2 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .md\:grid-cols-3 { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  .md\:grid-cols-4 { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  .md\:flex-row { flex-direction: row; }
  .md\:p-8 { padding: 2rem; }
}"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_react_lucide_and_unknown_imports_and_default_export() {
        let src = r#"
import React, { useState, useEffect as useEff } from 'react';
import { Play, ChevronRight as NextIcon } from "lucide-react";
import { LineChart } from "recharts";
import './unused.css';

interface Props {
  label: string;
}

type Mode = 'a' | 'b';

export default function Counter({ label }: Props) {
  const [n, setN] = useState<number>(0);
  return <button onClick={() => setN((prev: number) => prev + 1)}><Play /> {label}: {n}</button>;
}
"#;
        let js = transpile_react(src);
        assert!(js.contains("const React = window.__HerbariumReact;"));
        assert!(js.contains("const { useState, useEffect: useEff } = window.__HerbariumReact;"));
        assert!(js.contains("const { Play, ChevronRight: NextIcon } = window.__HerbariumLucide;"));
        assert!(js.contains("const { LineChart } = window.__HerbariumStub(\"recharts\");"));
        assert!(!js.contains("interface Props"));
        assert!(!js.contains("type Mode"));
        assert!(js.contains("function Counter({ label })"));
        assert!(js.contains("useState(0)"));
        assert!(js.contains("var __HerbariumDefaultExport = Counter;"));
        assert!(js.contains("__h(\"button\","));
        assert!(js.contains("__h(Play, null)"));
    }

    #[test]
    fn transpiles_jsx_fragments_spreads_booleans_and_dotted_components() {
        let src = r#"
export default function Demo(props) {
  return (
    <>
      <Card.Header title="Hello &amp; Welcome" disabled {...props} />
      <div className="box">{/* comment */}<span>Body</span></div>
    </>
  );
}
"#;
        let js = transpile_react(src);
        assert!(js.contains("__h(__Fragment, null,"));
        assert!(js.contains("__h(Card.Header, Object.assign({}, {\"title\": \"Hello & Welcome\", \"disabled\": true}, props))"));
        assert!(
            js.contains("__h(\"div\", {\"className\": \"box\"}, __h(\"span\", null, \"Body\"))")
        );
        assert!(!js.contains("/* comment */"));
    }

    #[test]
    fn preserves_js_comparisons_and_never_mistakes_them_for_jsx() {
        let src = r#"
export default function Check({ a, b, items }) {
  const ok = a < b && items.length <= 10 && a < 5;
  const label = a < b ? <span>less</span> : <span>more</span>;
  const re = /<div>/g;
  return <div>{ok ? label : "nope"}{re.source}</div>;
}
"#;
        let js = transpile_react(src);
        assert!(js.contains("a < b && items.length <= 10 && a < 5"));
        assert!(
            js.contains("a < b ? __h(\"span\", null, \"less\") : __h(\"span\", null, \"more\")")
        );
        assert!(js.contains("/<div>/g"));
    }

    #[test]
    fn strips_ts_as_assertions_without_corrupting_jsx_text() {
        let src = r#"
export default function Form() {
  const onInput = (e: any) => (e.target as HTMLInputElement).value;
  return <p onClick={onInput}>Save as draft</p>;
}
"#;
        let js = transpile_react(src);
        assert!(!js.contains("as HTMLInputElement"));
        assert!(js.contains("(e.target).value"));
        assert!(js.contains("\"Save as draft\""));
    }

    #[test]
    fn handles_apostrophes_and_comparisons_in_jsx_text() {
        let src = r#"
export default function Note() {
  return <p>Don't panic — it's offline</p>;
}
"#;
        let js = transpile_react(src);
        assert!(js.contains("__h(\"p\", null, \"Don't panic — it's offline\")"));
        assert!(js.contains("var __HerbariumDefaultExport = Note;"));
    }

    #[test]
    fn react_page_escapes_script_close_and_passes_offline_csp() {
        let src = r#"
export default function App() {
  const snippet = "</script><script>alert(1)</script>";
  return <div>{snippet}</div>;
}
"#;
        let html = react_page(src, "Demo <App>");
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<title>Demo &lt;App&gt;</title>"));
        assert!(html.contains("window.__HerbariumReact"));
        // Only the two intentional closing script tags should exist.
        assert_eq!(html.matches("</script>").count(), 2);
        assert!(html.contains("<\\/script>"));
        assert!(!html.contains("eval("));
        assert!(!html.contains("new Function"));
        assert!(!html.contains("https://"));
    }
}
