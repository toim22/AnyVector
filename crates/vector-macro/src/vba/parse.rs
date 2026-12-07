//! The parser of VBA modules.

use super::ast::*;
use super::lex::{lex, Tok, Token};
use super::value::{Res, Value, VbaError};

pub fn parse_module(name: &str, src: &str) -> Res<ModuleAst> {
    let toks = lex(src)?;
    let mut p = Parser { t: toks, i: 0 };
    let mut m = ModuleAst { name: name.to_string(), ..Default::default() };
    loop {
        p.skip_eols();
        if p.at_end() {
            break;
        }
        let line = p.line();
        // scope words before a procedure or declaration
        let mut public = true;
        let mut j = p.i;
        while let Some(w) = p.word_at(j) {
            match w.as_str() {
                "public" | "global" => public = true,
                "private" | "friend" => public = false,
                "static" => {}
                _ => break,
            }
            j += 1;
        }
        let kw = p.word_at(j).unwrap_or_default();
        let is_proc = matches!(kw.as_str(), "sub" | "function") || (kw == "property" && matches!(p.word_at(j + 1).as_deref(), Some("get" | "let" | "set")));
        if is_proc {
            p.i = j;
            let proc = p.parse_proc(public)?;
            m.procs.push(proc);
        } else if matches!(kw.as_str(), "option" | "implements" | "enum" | "type") {
            if matches!(kw.as_str(), "enum" | "type") {
                // skip to End Enum / End Type
                while !p.at_end() && !(p.word_at(p.i).as_deref() == Some("end") && matches!(p.word_at(p.i + 1).as_deref(), Some("enum" | "type"))) {
                    p.i += 1;
                }
            }
            p.skip_line();
        } else if kw == "declare" {
            m.decls.push(Stmt { line, kind: StmtKind::Forbidden("Declare".into()) });
            p.skip_line();
        } else if matches!(kw.as_str(), "dim" | "const" | "redim") || p.word_at(j).is_some() {
            p.i = j;
            let s = p.parse_stmt()?;
            m.decls.push(s);
            p.skip_line();
        } else {
            p.skip_line();
        }
    }
    Ok(m)
}

struct Parser {
    t: Vec<Token>,
    i: usize,
}

impl Parser {
    fn at_end(&self) -> bool {
        self.i >= self.t.len()
    }
    fn line(&self) -> usize {
        self.t.get(self.i).or_else(|| self.t.last()).map_or(0, |t| t.line)
    }
    fn err(&self, m: impl Into<String>) -> VbaError {
        VbaError { number: 1, description: format!("Syntax error: {}", m.into()), line: self.line() }
    }
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i).map(|t| &t.tok)
    }
    fn word_at(&self, j: usize) -> Option<String> {
        match self.t.get(j).map(|t| &t.tok) {
            Some(Tok::Ident(s)) => Some(s.to_lowercase()),
            _ => None,
        }
    }
    fn word(&self) -> Option<String> {
        self.word_at(self.i)
    }
    fn skip_eols(&mut self) {
        while matches!(self.peek(), Some(Tok::Eol | Tok::Colon)) {
            self.i += 1;
        }
    }
    fn skip_line(&mut self) {
        while !matches!(self.peek(), Some(Tok::Eol) | None) {
            self.i += 1;
        }
    }
    fn is_op(&self, o: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(x)) if *x == o)
    }
    fn eat_op(&mut self, o: &str) -> bool {
        if self.is_op(o) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect_op(&mut self, o: &str) -> Res<()> {
        if self.eat_op(o) {
            Ok(())
        } else {
            Err(self.err(format!("expected '{o}'")))
        }
    }
    fn is_word(&self, w: &str) -> bool {
        self.word().as_deref() == Some(w)
    }
    fn eat_word(&mut self, w: &str) -> bool {
        if self.is_word(w) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect_word(&mut self, w: &str) -> Res<()> {
        if self.eat_word(w) {
            Ok(())
        } else {
            Err(self.err(format!("expected {w}")))
        }
    }
    fn ident(&mut self) -> Res<String> {
        match self.peek() {
            Some(Tok::Ident(s)) => {
                let s = s.clone();
                self.i += 1;
                Ok(s)
            }
            _ => Err(self.err("expected a name")),
        }
    }
    fn end_of_stmt(&self) -> bool {
        matches!(self.peek(), Some(Tok::Eol | Tok::Colon) | None)
    }

    // ------------------------------------------------------------------ procedures
    fn parse_proc(&mut self, public: bool) -> Res<Proc> {
        let line = self.line();
        let kw = self.ident()?.to_lowercase();
        let (is_function, property) = match kw.as_str() {
            "function" => (true, false),
            "property" => {
                let g = self.ident()?.to_lowercase();
                (g == "get", true)
            }
            _ => (false, false),
        };
        let name = self.ident()?;
        let mut params = vec![];
        if self.eat_op("(") {
            while !self.is_op(")") {
                let mut p = Param { name: String::new(), by_val: false, optional: false, param_array: false, ty: None, default: None };
                loop {
                    if self.eat_word("byval") {
                        p.by_val = true;
                    } else if self.eat_word("byref") {
                    } else if self.eat_word("optional") {
                        p.optional = true;
                    } else if self.eat_word("paramarray") {
                        p.param_array = true;
                    } else {
                        break;
                    }
                }
                p.name = self.ident()?;
                if self.eat_op("(") {
                    self.expect_op(")")?;
                }
                if self.eat_word("as") {
                    p.ty = Some(self.type_name()?);
                }
                if self.eat_op("=") {
                    p.default = Some(self.expr()?);
                }
                params.push(p);
                if !self.eat_op(",") {
                    break;
                }
            }
            self.expect_op(")")?;
        }
        let mut ret = None;
        if self.eat_word("as") {
            ret = Some(self.type_name()?);
        }
        let end: &[&str] = match kw.as_str() {
            "function" => &["end", "function"],
            "property" => &["end", "property"],
            _ => &["end", "sub"],
        };
        let body = self.block(&[end])?;
        self.i += 2; // End Sub
        Ok(Proc { name, is_function, public, property, params, ret, body, line })
    }

    fn type_name(&mut self) -> Res<String> {
        let mut n = self.ident()?;
        while self.eat_op(".") {
            n.push('.');
            n.push_str(&self.ident()?);
        }
        Ok(n.to_lowercase())
    }

    // ------------------------------------------------------------------ blocks
    /// Does a block end here? `ends` are word sequences like ["end","if"], ["else"], ["next"].
    fn at_terminator(&self, ends: &[&[&str]]) -> bool {
        ends.iter().any(|seq| seq.iter().enumerate().all(|(k, w)| self.word_at(self.i + k).as_deref() == Some(*w)))
    }

    /// Statements up to (not past) one of the terminators.
    fn block(&mut self, ends: &[&[&str]]) -> Res<Vec<Stmt>> {
        let mut out = vec![];
        loop {
            self.skip_eols();
            if self.at_end() {
                return Err(VbaError { number: 1, description: format!("Syntax error: missing End ({})", ends.first().map(|e| e.join(" ")).unwrap_or_default()), line: self.line() });
            }
            if self.at_terminator(ends) {
                return Ok(out);
            }
            out.push(self.parse_stmt()?);
        }
    }

    fn parse_stmt(&mut self) -> Res<Stmt> {
        let line = self.line();
        let kind = self.parse_stmt_kind()?;
        Ok(Stmt { line, kind })
    }

    fn parse_stmt_kind(&mut self) -> Res<StmtKind> {
        let w = self.word().unwrap_or_default();
        // a label: a name alone before ':' at the start of a line
        if matches!(self.t.get(self.i + 1).map(|t| &t.tok), Some(Tok::Colon)) && matches!(self.peek(), Some(Tok::Ident(_))) && !is_keyword(&w) && (self.i == 0 || matches!(self.t[self.i - 1].tok, Tok::Eol)) {
            let name = self.ident()?;
            self.i += 1;
            return Ok(StmtKind::Label(name.to_lowercase()));
        }
        match w.as_str() {
            "dim" | "static" | "private" | "public" => {
                self.i += 1;
                if self.is_word("const") {
                    self.i += 1;
                    return self.const_stmt();
                }
                Ok(StmtKind::Dim(self.dim_items()?))
            }
            "const" => {
                self.i += 1;
                self.const_stmt()
            }
            "redim" => {
                self.i += 1;
                let keep = self.eat_word("preserve");
                Ok(StmtKind::ReDim(self.dim_items()?, keep))
            }
            "set" => {
                self.i += 1;
                let target = self.postfix()?;
                self.expect_op("=")?;
                let value = self.expr()?;
                Ok(StmtKind::Assign { target, value, set: true })
            }
            "let" => {
                self.i += 1;
                let target = self.postfix()?;
                self.expect_op("=")?;
                let value = self.expr()?;
                Ok(StmtKind::Assign { target, value, set: false })
            }
            "call" => {
                self.i += 1;
                let e = self.postfix()?;
                Ok(StmtKind::Call(e))
            }
            "if" => self.if_stmt(),
            "for" => self.for_stmt(),
            "do" => self.do_stmt(),
            "while" => {
                self.i += 1;
                let c = self.expr()?;
                let body = self.block(&[&["wend"]])?;
                self.i += 1;
                Ok(StmtKind::Do { pre: Some((false, c)), post: None, body })
            }
            "select" => self.select_stmt(),
            "with" => {
                self.i += 1;
                let e = self.expr()?;
                let body = self.block(&[&["end", "with"]])?;
                self.i += 2;
                Ok(StmtKind::With(e, body))
            }
            "exit" => {
                self.i += 1;
                let k = self.ident()?.to_lowercase();
                Ok(match k.as_str() {
                    "sub" | "property" => StmtKind::ExitSub,
                    "function" => StmtKind::ExitFunction,
                    "for" => StmtKind::ExitFor,
                    "do" => StmtKind::ExitDo,
                    _ => return Err(self.err("bad Exit")),
                })
            }
            "on" => {
                self.i += 1;
                self.expect_word("error")?;
                if self.eat_word("resume") {
                    self.expect_word("next")?;
                    Ok(StmtKind::OnError(OnError::ResumeNext))
                } else {
                    self.expect_word("goto")?;
                    if matches!(self.peek(), Some(Tok::Num(_))) {
                        self.i += 1;
                        Ok(StmtKind::OnError(OnError::Goto0))
                    } else {
                        Ok(StmtKind::OnError(OnError::Label(self.ident()?.to_lowercase())))
                    }
                }
            }
            "goto" => {
                self.i += 1;
                Ok(StmtKind::Goto(self.ident()?.to_lowercase()))
            }
            "declare" | "open" | "close" | "kill" | "shell" | "mkdir" | "rmdir" | "chdir" | "put" | "write" | "filecopy" | "sendkeys" | "appactivate" if !self.next_is_assign() => {
                self.skip_line();
                Ok(StmtKind::Forbidden(w))
            }
            "end" => {
                self.i += 1;
                Ok(StmtKind::ExitSub)
            }
            "randomize" | "doevents" | "beep" | "stop" => {
                self.i += 1;
                self.skip_line();
                Ok(StmtKind::Nop)
            }
            "debug" => {
                self.skip_line();
                Ok(StmtKind::Nop)
            }
            _ => self.assign_or_call(),
        }
    }

    fn next_is_assign(&self) -> bool {
        matches!(self.t.get(self.i + 1).map(|t| &t.tok), Some(Tok::Op("=")))
    }

    fn const_stmt(&mut self) -> Res<StmtKind> {
        let mut items = vec![];
        loop {
            let n = self.ident()?;
            if self.eat_word("as") {
                self.type_name()?;
            }
            self.expect_op("=")?;
            items.push((n.to_lowercase(), self.expr()?));
            if !self.eat_op(",") {
                break;
            }
        }
        Ok(StmtKind::Const(items))
    }

    fn dim_items(&mut self) -> Res<Vec<DimItem>> {
        let mut items = vec![];
        loop {
            let name = self.ident()?.to_lowercase();
            let mut dims = vec![];
            let mut array = false;
            if self.eat_op("(") {
                array = true;
                while !self.is_op(")") {
                    let a = self.expr()?;
                    if self.eat_word("to") {
                        dims.push((Some(a), self.expr()?));
                    } else {
                        dims.push((None, a));
                    }
                    if !self.eat_op(",") {
                        break;
                    }
                }
                self.expect_op(")")?;
            }
            let mut ty = None;
            let mut new = false;
            if self.eat_word("as") {
                new = self.eat_word("new");
                ty = Some(self.type_name()?);
                // String * n
                if self.eat_op("*") {
                    self.expr()?;
                }
            }
            items.push(DimItem { name, ty, dims, array, new });
            if !self.eat_op(",") {
                break;
            }
        }
        Ok(items)
    }

    fn assign_or_call(&mut self) -> Res<StmtKind> {
        let e = self.postfix()?;
        if self.eat_op("=") {
            let value = self.expr()?;
            return Ok(StmtKind::Assign { target: e, value, set: false });
        }
        // a call without parentheses: the rest of the statement is its arguments
        if !self.end_of_stmt() && !self.is_word("else") {
            let args = self.args_until_end()?;
            return Ok(StmtKind::Call(Expr::Index(Box::new(e), args)));
        }
        Ok(StmtKind::Call(e))
    }

    fn args_until_end(&mut self) -> Res<Vec<Expr>> {
        let mut args = vec![];
        loop {
            // a skipped argument: `f a, , b`
            if self.is_op(",") {
                args.push(Expr::Lit(Value::Empty));
                self.i += 1;
                continue;
            }
            args.push(self.arg()?);
            if !self.eat_op(",") {
                break;
            }
        }
        Ok(args)
    }

    /// One argument; a named argument `Name:=value` keeps the value only.
    fn arg(&mut self) -> Res<Expr> {
        // a named argument is taken by position, so it never gets a result written back
        let mut copy = false;
        if matches!(self.peek(), Some(Tok::Ident(_))) && matches!(self.t.get(self.i + 1).map(|t| &t.tok), Some(Tok::Op(":="))) {
            self.i += 2;
            copy = true;
        }
        // `ByVal x` in a call: the value is passed, the variable stays
        if self.eat_word("byval") {
            copy = true;
        }
        let e = self.expr()?;
        Ok(if copy && matches!(e, Expr::Name(_)) { Expr::Paren(Box::new(e)) } else { e })
    }

    fn if_stmt(&mut self) -> Res<StmtKind> {
        self.i += 1;
        let cond = self.expr()?;
        self.expect_word("then")?;
        if !matches!(self.peek(), Some(Tok::Eol) | None) {
            // a single-line If
            let mut then = vec![];
            while !self.is_word("else") && !matches!(self.peek(), Some(Tok::Eol) | None) {
                if matches!(self.peek(), Some(Tok::Colon)) {
                    self.i += 1;
                    continue;
                }
                then.push(self.parse_stmt()?);
            }
            let mut otherwise = vec![];
            if self.eat_word("else") {
                while !matches!(self.peek(), Some(Tok::Eol) | None) {
                    if matches!(self.peek(), Some(Tok::Colon)) {
                        self.i += 1;
                        continue;
                    }
                    otherwise.push(self.parse_stmt()?);
                }
            }
            return Ok(StmtKind::If { branches: vec![(cond, then)], otherwise });
        }
        let mut branches = vec![];
        let mut otherwise = vec![];
        let mut cond = cond;
        loop {
            let body = self.block(&[&["elseif"], &["else"], &["end", "if"]])?;
            branches.push((cond.clone(), body));
            if self.eat_word("elseif") {
                cond = self.expr()?;
                self.expect_word("then")?;
            } else if self.eat_word("else") {
                otherwise = self.block(&[&["end", "if"]])?;
                self.i += 2;
                break;
            } else {
                self.i += 2;
                break;
            }
        }
        Ok(StmtKind::If { branches, otherwise })
    }

    fn for_stmt(&mut self) -> Res<StmtKind> {
        self.i += 1;
        if self.eat_word("each") {
            let var = self.ident()?.to_lowercase();
            self.expect_word("in")?;
            let coll = self.expr()?;
            let body = self.block(&[&["next"]])?;
            self.i += 1;
            self.skip_next_name();
            return Ok(StmtKind::ForEach { var, coll, body });
        }
        let var = self.ident()?.to_lowercase();
        self.expect_op("=")?;
        let from = self.expr()?;
        self.expect_word("to")?;
        let to = self.expr()?;
        let step = if self.eat_word("step") { Some(self.expr()?) } else { None };
        let body = self.block(&[&["next"]])?;
        self.i += 1;
        self.skip_next_name();
        Ok(StmtKind::For { var, from, to, step, body })
    }

    /// `Next i` or `Next i, j`: the names are not needed.
    fn skip_next_name(&mut self) {
        while matches!(self.peek(), Some(Tok::Ident(_))) || self.is_op(",") {
            self.i += 1;
        }
    }

    fn do_stmt(&mut self) -> Res<StmtKind> {
        self.i += 1;
        let mut pre = None;
        if self.is_word("while") || self.is_word("until") {
            let until = self.is_word("until");
            self.i += 1;
            pre = Some((until, self.expr()?));
        }
        let body = self.block(&[&["loop"]])?;
        self.i += 1;
        let mut post = None;
        if self.is_word("while") || self.is_word("until") {
            let until = self.is_word("until");
            self.i += 1;
            post = Some((until, self.expr()?));
        }
        Ok(StmtKind::Do { pre, post, body })
    }

    fn select_stmt(&mut self) -> Res<StmtKind> {
        self.i += 1;
        self.expect_word("case")?;
        let expr = self.expr()?;
        let mut cases = vec![];
        let mut otherwise = vec![];
        self.skip_eols();
        while self.is_word("case") {
            self.i += 1;
            if self.eat_word("else") {
                otherwise = self.block(&[&["case"], &["end", "select"]])?;
                continue;
            }
            let mut tests = vec![];
            loop {
                if self.eat_word("is") {
                    let op = self.cmp_op().ok_or_else(|| self.err("expected a comparison"))?;
                    tests.push(CaseTest::Is(op, self.expr()?));
                } else {
                    let a = self.expr()?;
                    if self.eat_word("to") {
                        tests.push(CaseTest::Range(a, self.expr()?));
                    } else {
                        tests.push(CaseTest::Value(a));
                    }
                }
                if !self.eat_op(",") {
                    break;
                }
            }
            let body = self.block(&[&["case"], &["end", "select"]])?;
            cases.push((tests, body));
        }
        if !self.at_terminator(&[&["end", "select"]]) {
            return Err(self.err("expected End Select"));
        }
        self.i += 2;
        Ok(StmtKind::Select { expr, cases, otherwise })
    }

    fn cmp_op(&mut self) -> Option<Bin> {
        let op = match self.peek() {
            Some(Tok::Op("=")) => Bin::Eq,
            Some(Tok::Op("<>")) => Bin::Ne,
            Some(Tok::Op("<")) => Bin::Lt,
            Some(Tok::Op(">")) => Bin::Gt,
            Some(Tok::Op("<=")) => Bin::Le,
            Some(Tok::Op(">=")) => Bin::Ge,
            _ => return None,
        };
        self.i += 1;
        Some(op)
    }

    // ------------------------------------------------------------------ expressions
    pub fn expr(&mut self) -> Res<Expr> {
        self.imp()
    }

    fn bin_level(&mut self, next: fn(&mut Parser) -> Res<Expr>, ops: &[(&str, Bin)]) -> Res<Expr> {
        let mut l = next(self)?;
        loop {
            let Some(w) = self.word() else { break };
            let Some((_, op)) = ops.iter().find(|(n, _)| *n == w) else { break };
            self.i += 1;
            let r = next(self)?;
            l = Expr::Bin(*op, Box::new(l), Box::new(r));
        }
        Ok(l)
    }

    fn imp(&mut self) -> Res<Expr> {
        self.bin_level(Parser::eqv, &[("imp", Bin::Imp)])
    }
    fn eqv(&mut self) -> Res<Expr> {
        self.bin_level(Parser::xor, &[("eqv", Bin::Eqv)])
    }
    fn xor(&mut self) -> Res<Expr> {
        self.bin_level(Parser::or, &[("xor", Bin::Xor)])
    }
    fn or(&mut self) -> Res<Expr> {
        self.bin_level(Parser::and, &[("or", Bin::Or)])
    }
    fn and(&mut self) -> Res<Expr> {
        self.bin_level(Parser::not, &[("and", Bin::And)])
    }
    fn not(&mut self) -> Res<Expr> {
        if self.eat_word("not") {
            return Ok(Expr::Not(Box::new(self.not()?)));
        }
        self.comparison()
    }
    fn comparison(&mut self) -> Res<Expr> {
        let mut l = self.concat()?;
        loop {
            let op = if let Some(op) = self.cmp_op() {
                op
            } else if self.eat_word("is") {
                Bin::Is
            } else if self.eat_word("like") {
                Bin::Like
            } else {
                break;
            };
            let r = self.concat()?;
            l = Expr::Bin(op, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn concat(&mut self) -> Res<Expr> {
        let mut l = self.additive()?;
        while self.eat_op("&") {
            let r = self.additive()?;
            l = Expr::Bin(Bin::Concat, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn additive(&mut self) -> Res<Expr> {
        let mut l = self.modulo()?;
        loop {
            let op = if self.eat_op("+") {
                Bin::Add
            } else if self.eat_op("-") {
                Bin::Sub
            } else {
                break;
            };
            let r = self.modulo()?;
            l = Expr::Bin(op, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn modulo(&mut self) -> Res<Expr> {
        let mut l = self.intdiv()?;
        while self.eat_word("mod") {
            let r = self.intdiv()?;
            l = Expr::Bin(Bin::Mod, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn intdiv(&mut self) -> Res<Expr> {
        let mut l = self.mul()?;
        while self.eat_op("\\") {
            let r = self.mul()?;
            l = Expr::Bin(Bin::IntDiv, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn mul(&mut self) -> Res<Expr> {
        let mut l = self.unary()?;
        loop {
            let op = if self.eat_op("*") {
                Bin::Mul
            } else if self.eat_op("/") {
                Bin::Div
            } else {
                break;
            };
            let r = self.unary()?;
            l = Expr::Bin(op, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn unary(&mut self) -> Res<Expr> {
        if self.eat_op("-") {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat_op("+") {
            return self.unary();
        }
        self.power()
    }
    fn power(&mut self) -> Res<Expr> {
        let l = self.postfix()?;
        if self.eat_op("^") {
            let r = if self.eat_op("-") { Expr::Neg(Box::new(self.power()?)) } else { self.power()? };
            return Ok(Expr::Bin(Bin::Pow, Box::new(l), Box::new(r)));
        }
        Ok(l)
    }

    fn primary(&mut self) -> Res<Expr> {
        match self.peek().cloned() {
            Some(Tok::Num(n)) => {
                self.i += 1;
                Ok(Expr::Lit(n.value()))
            }
            Some(Tok::Str(s)) => {
                self.i += 1;
                Ok(Expr::Lit(Value::Str(s)))
            }
            Some(Tok::Op("(")) => {
                self.i += 1;
                let e = self.expr()?;
                self.expect_op(")")?;
                Ok(if matches!(e, Expr::Name(_)) { Expr::Paren(Box::new(e)) } else { e })
            }
            Some(Tok::Op(".")) => {
                self.i += 1;
                Ok(Expr::WithMember(self.ident()?.to_lowercase()))
            }
            Some(Tok::Ident(s)) => {
                self.i += 1;
                match s.to_lowercase().as_str() {
                    "true" => Ok(Expr::Lit(Value::Bool(true))),
                    "false" => Ok(Expr::Lit(Value::Bool(false))),
                    "nothing" => Ok(Expr::Lit(Value::Nothing)),
                    "empty" => Ok(Expr::Lit(Value::Empty)),
                    "null" => Ok(Expr::Lit(Value::Null)),
                    "new" => Ok(Expr::New(self.type_name()?)),
                    n => Ok(Expr::Name(n.to_string())),
                }
            }
            _ => Err(self.err("expected an expression")),
        }
    }

    fn postfix(&mut self) -> Res<Expr> {
        let mut e = self.primary()?;
        loop {
            // `MsgBox .Add(3)`: a dot after a space starts an argument, not a member of the name before it
            let spaced_dot = self.is_op(".") && self.t[self.i].space && matches!(e, Expr::Name(_));
            if (self.is_op(".") || self.is_op("!")) && !spaced_dot {
                self.i += 1;
                let n = self.ident()?.to_lowercase();
                e = Expr::Member(Box::new(e), n);
            } else if self.is_op("(") {
                self.i += 1;
                let mut args = vec![];
                while !self.is_op(")") {
                    if self.is_op(",") {
                        args.push(Expr::Lit(Value::Empty));
                        self.i += 1;
                        continue;
                    }
                    args.push(self.arg()?);
                    if !self.eat_op(",") {
                        break;
                    }
                }
                self.expect_op(")")?;
                e = Expr::Index(Box::new(e), args);
            } else {
                break;
            }
        }
        Ok(e)
    }
}

fn is_keyword(w: &str) -> bool {
    matches!(
        w,
        "case" | "else" | "elseif" | "end" | "loop" | "next" | "wend" | "then" | "to" | "step" | "do" | "for" | "while" | "until" | "if" | "select" | "with" | "sub" | "function" | "dim" | "set" | "let" | "call" | "exit" | "on" | "goto" | "const" | "redim" | "public" | "private" | "static"
    )
}
