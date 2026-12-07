//! The interpreter: runs the procedures of parsed modules against a host application's objects.

use super::ast::*;
use super::builtins;
use super::value::{round_even, Handle, Res, Value, VbaError};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// What a host application (the program running the macro) gives a macro: its global names and the
/// members of its objects.
pub trait Host {
    /// A name of the application's global scope (`ActiveDocument`, `Application`, a constant like
    /// `cdrInch`); None if it has no such name.
    fn global(&mut self, name: &str) -> Res<Option<Value>>;
    /// `obj.name(args)`: a property read or a method call (name "" = the object's default member).
    fn get(&mut self, obj: Handle, name: &str, args: &[Value]) -> Res<Value>;
    /// `obj.name(args) = value`.
    fn set(&mut self, obj: Handle, name: &str, args: &[Value], value: Value) -> Res<()>;
    /// The items `For Each` goes through.
    fn items(&mut self, obj: Handle) -> Res<Vec<Value>>;
    /// MsgBox: the button pressed (1 OK, 2 Cancel, 6 Yes, 7 No).
    fn msgbox(&mut self, prompt: &str, buttons: i64, title: &str) -> i64;
    /// InputBox: the text typed, None if cancelled.
    fn input_box(&mut self, prompt: &str, title: &str, default: &str) -> Option<String>;
    /// The values a host method just called gave back in its arguments (`GetSize w, h`), by position.
    fn take_outputs(&mut self) -> Vec<Option<Value>> {
        vec![]
    }
    /// `GetSetting(app, section, key, default)`: the macro's stored settings (the registry in VBA).
    fn get_setting(&mut self, _app: &str, _section: &str, _key: &str, default: &str) -> String {
        default.to_string()
    }
    /// `SaveSetting app, section, key, value`.
    fn save_setting(&mut self, _app: &str, _section: &str, _key: &str, _value: &str) {}
    /// `DeleteSetting app[, section[, key]]`.
    fn delete_setting(&mut self, _app: &str, _section: Option<&str>, _key: Option<&str>) {}
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ty {
    Variant,
    Int,
    Double,
    Str,
    Bool,
    Obj,
}

fn ty_of(name: Option<&str>) -> Ty {
    match name {
        None | Some("variant") => Ty::Variant,
        Some("integer" | "long" | "byte" | "longlong" | "longptr") => Ty::Int,
        Some("double" | "single" | "currency" | "decimal") => Ty::Double,
        Some("string") => Ty::Str,
        Some("boolean") => Ty::Bool,
        Some("object") | Some(_) => Ty::Obj,
    }
}

/// A `Dim x As New Collection` starts with a collection.
fn dim_default(item: &DimItem, ty: Ty) -> Value {
    match (&item.ty, ty) {
        (Some(t), Ty::Obj) if t == "collection" && item.new => Value::Coll(Rc::new(RefCell::new(vec![]))),
        _ => default_of(ty),
    }
}

fn default_of(t: Ty) -> Value {
    match t {
        Ty::Variant => Value::Empty,
        Ty::Int => Value::Int(0),
        Ty::Double => Value::Double(0.0),
        Ty::Str => Value::Str(String::new()),
        Ty::Bool => Value::Bool(false),
        Ty::Obj => Value::Nothing,
    }
}

fn coerce(t: Ty, v: Value) -> Res<Value> {
    Ok(match (t, v) {
        (Ty::Variant | Ty::Obj, v) => v,
        (Ty::Int, v) => Value::Int(v.to_i64()?),
        (Ty::Double, v) => Value::Double(v.to_f64()?),
        (Ty::Str, v) => Value::Str(v.to_str()?),
        (Ty::Bool, v) => Value::Bool(v.to_bool()?),
    })
}

#[derive(Clone)]
struct Var {
    v: Value,
    ty: Ty,
}

enum OnErr {
    Off,
    ResumeNext,
    Label(String),
}

struct Frame {
    vars: HashMap<String, Var>,
    with: Vec<Value>,
    on_error: OnErr,
}

#[derive(PartialEq, Debug)]
enum Flow {
    Normal,
    ExitProc,
    ExitFor,
    ExitDo,
    Goto(String),
}

pub struct Interp<'h> {
    host: &'h mut dyn Host,
    mods: Vec<Rc<ModuleAst>>,
    /// module-level variables and constants
    globals: HashMap<String, Var>,
    ops: u64,
    max_ops: u64,
    depth: usize,
    /// `Err`: number, description
    err: (i32, String),
    /// the commands of the run so far (for the host to read back)
    pub trace: Vec<String>,
    /// What the last procedure call left in its ByRef parameters (aligned with its arguments).
    out: Vec<Option<Value>>,
}

impl<'h> Interp<'h> {
    pub fn new(host: &'h mut dyn Host, mods: Vec<ModuleAst>) -> Interp<'h> {
        Interp { host, mods: mods.into_iter().map(Rc::new).collect(), globals: HashMap::new(), ops: 0, max_ops: 20_000_000, depth: 0, err: (0, String::new()), trace: vec![], out: vec![] }
    }

    /// The most operations a run may do (a loop that never ends stops with an error instead).
    pub fn set_max_ops(&mut self, n: u64) {
        self.max_ops = n;
    }

    /// The macros: public procedures without parameters, as (module, name).
    pub fn macros(&self) -> Vec<(String, String)> {
        self.mods.iter().flat_map(|m| m.procs.iter().filter(|p| p.public && p.params.is_empty() && !p.is_function && !p.property).map(|p| (m.name.clone(), p.name.clone()))).collect()
    }

    /// Run the macro `proc` (of `module` when given).
    pub fn run(&mut self, module: Option<&str>, proc: &str) -> Res<()> {
        // module-level variables
        for mi in 0..self.mods.len() {
            let m = self.mods[mi].clone();
            let mut f = Frame { vars: HashMap::new(), with: vec![], on_error: OnErr::Off };
            for s in &m.decls {
                // a `Declare` (a call into a library) is not allowed: calling it fails, the rest still runs
                if matches!(s.kind, StmtKind::Forbidden(_)) {
                    continue;
                }
                self.exec_stmt(&mut f, s)?;
            }
            for (k, v) in f.vars {
                self.globals.insert(k, v);
            }
        }
        let (mi, pi) = self.find_proc(module, &proc.to_lowercase()).ok_or_else(|| VbaError::new(35, format!("Sub or Function not defined: {proc}")))?;
        self.call_proc(mi, pi, vec![])?;
        Ok(())
    }

    fn find_proc(&self, module: Option<&str>, name: &str) -> Option<(usize, usize)> {
        for (mi, m) in self.mods.iter().enumerate() {
            if module.is_some_and(|x| !x.eq_ignore_ascii_case(&m.name)) {
                continue;
            }
            if let Some(pi) = m.procs.iter().position(|p| p.name.eq_ignore_ascii_case(name)) {
                return Some((mi, pi));
            }
        }
        None
    }

    fn tick(&mut self) -> Res<()> {
        self.ops += 1;
        if self.ops > self.max_ops {
            return Err(VbaError::new(9999, "The macro was stopped: it ran for too long"));
        }
        Ok(())
    }

    // ------------------------------------------------------------------ procedures
    fn call_proc(&mut self, mi: usize, pi: usize, args: Vec<Value>) -> Res<Value> {
        self.depth += 1;
        if self.depth > 200 {
            self.depth -= 1;
            return Err(VbaError::new(28, "Out of stack space"));
        }
        let r = self.call_proc_body(mi, pi, args);
        self.depth -= 1;
        r
    }

    fn call_proc_body(&mut self, mi: usize, pi: usize, args: Vec<Value>) -> Res<Value> {
        let m = self.mods[mi].clone();
        let proc = &m.procs[pi];
        let mut f = Frame { vars: HashMap::new(), with: vec![], on_error: OnErr::Off };
        let mut it = args.into_iter();
        for p in &proc.params {
            let ty = ty_of(p.ty.as_deref());
            let v = if p.param_array {
                let rest: Vec<Value> = it.by_ref().collect();
                Value::Array(Rc::new(RefCell::new((0, rest))))
            } else {
                match it.next() {
                    Some(v) => coerce(ty, v)?,
                    None => match &p.default {
                        Some(d) => self.eval(&mut f, d)?,
                        None if p.optional => default_of(ty),
                        None => return Err(VbaError::new(449, "Argument not optional")),
                    },
                }
            };
            f.vars.insert(p.name.to_lowercase(), Var { v, ty });
        }
        let ret_ty = ty_of(proc.ret.as_deref());
        if proc.is_function {
            f.vars.insert(proc.name.to_lowercase(), Var { v: default_of(ret_ty), ty: ret_ty });
        }
        let result = self.run_body(&mut f, &proc.body);
        // ByRef parameters: the caller takes their final values back (copy-in, copy-out), also when the procedure fails
        self.out = proc.params.iter().map(|p| if p.by_val || p.param_array { None } else { f.vars.get(&p.name.to_lowercase()).map(|v| v.v.clone()) }).collect();
        result?;
        Ok(if proc.is_function { f.vars.get(&proc.name.to_lowercase()).map(|v| v.v.clone()).unwrap_or(Value::Empty) } else { Value::Empty })
    }

    fn run_body(&mut self, f: &mut Frame, body: &[Stmt]) -> Res<()> {
        let mut start = 0;
        loop {
            match self.exec_block(f, &body[start..])? {
                Flow::Goto(l) => {
                    let at = body.iter().position(|s| matches!(&s.kind, StmtKind::Label(x) if *x == l)).ok_or_else(|| VbaError::new(35, format!("Label not defined: {l}")))?;
                    start = at + 1;
                }
                _ => return Ok(()),
            }
        }
    }

    // ------------------------------------------------------------------ statements
    fn exec_block(&mut self, f: &mut Frame, stmts: &[Stmt]) -> Res<Flow> {
        for s in stmts {
            match self.exec_stmt(f, s) {
                Ok(Flow::Normal) => {}
                Ok(flow) => return Ok(flow),
                Err(mut e) => {
                    if e.line == 0 {
                        e.line = s.line;
                    }
                    // a stop from the operation limit cannot be handled
                    if e.number == 9999 {
                        return Err(e);
                    }
                    match &f.on_error {
                        OnErr::ResumeNext => {
                            self.err = (e.number, e.description.clone());
                        }
                        OnErr::Label(l) => {
                            self.err = (e.number, e.description.clone());
                            return Ok(Flow::Goto(l.clone()));
                        }
                        OnErr::Off => return Err(e),
                    }
                }
            }
        }
        Ok(Flow::Normal)
    }

    fn exec_stmt(&mut self, f: &mut Frame, s: &Stmt) -> Res<Flow> {
        self.tick()?;
        match &s.kind {
            StmtKind::Nop | StmtKind::Label(_) => {}
            StmtKind::Forbidden(w) => return Err(VbaError::new(70, format!("Permission denied: {w} is not allowed in a macro"))),
            StmtKind::Dim(items) | StmtKind::ReDim(items, _) => {
                let preserve = matches!(&s.kind, StmtKind::ReDim(_, true));
                for it in items {
                    let ty = ty_of(it.ty.as_deref());
                    if it.array {
                        let (lo, hi) = match it.dims.first() {
                            Some((lo, hi)) => (match lo { Some(e) => self.eval(f, e)?.to_i64()?, None => 0 }, self.eval(f, hi)?.to_i64()?),
                            None => (0, -1),
                        };
                        let n = (hi - lo + 1).max(0) as usize;
                        let mut data = vec![default_of(ty); n];
                        if preserve {
                            if let Some(Var { v: Value::Array(old), .. }) = f.vars.get(&it.name) {
                                for (i, x) in old.borrow().1.iter().enumerate().take(n) {
                                    data[i] = x.clone();
                                }
                            }
                        }
                        f.vars.insert(it.name.clone(), Var { v: Value::Array(Rc::new(RefCell::new((lo, data)))), ty: Ty::Variant });
                    } else {
                        f.vars.insert(it.name.clone(), Var { v: dim_default(it, ty), ty });
                    }
                }
            }
            StmtKind::Const(items) => {
                for (n, e) in items {
                    let v = self.eval(f, e)?;
                    f.vars.insert(n.clone(), Var { v, ty: Ty::Variant });
                }
            }
            StmtKind::Assign { target, value, set } => {
                let v = self.eval(f, value)?;
                let v = if !*set { self.let_value(v)? } else { v };
                self.assign(f, target, v)?;
            }
            StmtKind::Call(e) => {
                self.eval_call(f, e)?;
            }
            StmtKind::If { branches, otherwise } => {
                for (c, body) in branches {
                    if self.eval(f, c)?.to_bool()? {
                        return self.exec_block(f, body);
                    }
                }
                return self.exec_block(f, otherwise);
            }
            StmtKind::For { var, from, to, step, body } => {
                let from = self.eval(f, from)?;
                let to = self.eval(f, to)?;
                let step = match step {
                    Some(e) => self.eval(f, e)?,
                    None => Value::Int(1),
                };
                let ints = matches!((&from, &step), (Value::Int(_), Value::Int(_)));
                let (to_f, step_f) = (to.to_f64()?, step.to_f64()?);
                if step_f == 0.0 {
                    return Err(VbaError::new(5, "Invalid procedure call or argument"));
                }
                let start = if ints { Value::Int(from.to_i64()?) } else { Value::Double(from.to_f64()?) };
                self.set_var(f, var, start)?;
                loop {
                    self.tick()?;
                    let i = self.get_var(f, var).map(|v| v.to_f64()).transpose()?.unwrap_or(0.0);
                    if (step_f > 0.0 && i > to_f) || (step_f < 0.0 && i < to_f) {
                        break;
                    }
                    match self.exec_block(f, body)? {
                        Flow::ExitFor => break,
                        Flow::Normal => {}
                        other => return Ok(other),
                    }
                    let i = self.get_var(f, var).map(|v| v.to_f64()).transpose()?.unwrap_or(0.0) + step_f;
                    self.set_var(f, var, if ints { Value::Int(round_even(i)) } else { Value::Double(i) })?;
                }
            }
            StmtKind::ForEach { var, coll, body } => {
                let c = self.eval(f, coll)?;
                let items = match c {
                    Value::Array(a) => a.borrow().1.clone(),
                    Value::Coll(c) => c.borrow().clone(),
                    Value::Obj(h) => self.host.items(h)?,
                    _ => return Err(VbaError::new(438, "Object not a collection")),
                };
                for it in items {
                    self.tick()?;
                    self.set_var(f, var, it)?;
                    match self.exec_block(f, body)? {
                        Flow::ExitFor => break,
                        Flow::Normal => {}
                        other => return Ok(other),
                    }
                }
            }
            StmtKind::Do { pre, post, body } => loop {
                self.tick()?;
                if let Some((until, c)) = pre {
                    if self.eval(f, c)?.to_bool()? == *until {
                        break;
                    }
                }
                match self.exec_block(f, body)? {
                    Flow::ExitDo => break,
                    Flow::Normal => {}
                    other => return Ok(other),
                }
                if let Some((until, c)) = post {
                    if self.eval(f, c)?.to_bool()? == *until {
                        break;
                    }
                }
            },
            StmtKind::Select { expr, cases, otherwise } => {
                let v = self.eval(f, expr)?;
                for (tests, body) in cases {
                    for t in tests {
                        let hit = match t {
                            CaseTest::Value(e) => {
                                let x = self.eval(f, e)?;
                                builtins::compare(Bin::Eq, &v, &x)?
                            }
                            CaseTest::Range(a, b) => {
                                let (a, b) = (self.eval(f, a)?, self.eval(f, b)?);
                                builtins::compare(Bin::Ge, &v, &a)? && builtins::compare(Bin::Le, &v, &b)?
                            }
                            CaseTest::Is(op, e) => {
                                let x = self.eval(f, e)?;
                                builtins::compare(*op, &v, &x)?
                            }
                        };
                        if hit {
                            return self.exec_block(f, body);
                        }
                    }
                }
                return self.exec_block(f, otherwise);
            }
            StmtKind::With(e, body) => {
                let v = self.eval(f, e)?;
                f.with.push(v);
                let r = self.exec_block(f, body);
                f.with.pop();
                return r;
            }
            StmtKind::ExitSub | StmtKind::ExitFunction => return Ok(Flow::ExitProc),
            StmtKind::ExitFor => return Ok(Flow::ExitFor),
            StmtKind::ExitDo => return Ok(Flow::ExitDo),
            StmtKind::OnError(o) => {
                self.err = (0, String::new());
                f.on_error = match o {
                    OnError::ResumeNext => OnErr::ResumeNext,
                    OnError::Goto0 => OnErr::Off,
                    OnError::Label(l) => OnErr::Label(l.clone()),
                };
            }
            StmtKind::Goto(l) => return Ok(Flow::Goto(l.clone())),
        }
        Ok(Flow::Normal)
    }

    /// The value a plain `Let` assignment stores: an object stands for its default member only when
    /// the host says so; here it stays the object.
    fn let_value(&mut self, v: Value) -> Res<Value> {
        Ok(v)
    }

    // ------------------------------------------------------------------ variables
    fn get_var(&self, f: &Frame, name: &str) -> Option<Value> {
        f.vars.get(name).or_else(|| self.globals.get(name)).map(|v| v.v.clone())
    }

    fn set_var(&mut self, f: &mut Frame, name: &str, v: Value) -> Res<()> {
        if let Some(var) = f.vars.get_mut(name) {
            var.v = coerce(var.ty, v)?;
        } else if let Some(var) = self.globals.get_mut(name) {
            var.v = coerce(var.ty, v)?;
        } else {
            f.vars.insert(name.to_string(), Var { v, ty: Ty::Variant });
        }
        Ok(())
    }

    fn assign(&mut self, f: &mut Frame, target: &Expr, v: Value) -> Res<()> {
        match target {
            Expr::Name(n) => self.set_var(f, n, v),
            Expr::Member(base, name) => {
                let h = self.object_of(f, base)?;
                self.host.set(h, name, &[], v)
            }
            Expr::WithMember(name) => {
                let h = self.with_object(f)?;
                self.host.set(h, name, &[], v)
            }
            Expr::Index(base, args) => {
                let a = self.eval_args(f, args)?;
                match &**base {
                    Expr::Name(n) => match self.get_var(f, n) {
                        Some(Value::Array(arr)) => {
                            let i = a.first().ok_or_else(|| VbaError::new(9, "Subscript out of range"))?.to_i64()?;
                            let mut arr = arr.borrow_mut();
                            let k = i - arr.0;
                            if k < 0 || k as usize >= arr.1.len() {
                                return Err(VbaError::new(9, "Subscript out of range"));
                            }
                            arr.1[k as usize] = v;
                            Ok(())
                        }
                        Some(Value::Obj(h)) => self.host.set(h, "", &a, v),
                        _ => Err(VbaError::new(13, "Type mismatch")),
                    },
                    Expr::Member(b, name) => {
                        let h = self.object_of(f, b)?;
                        self.host.set(h, name, &a, v)
                    }
                    Expr::WithMember(name) => {
                        let h = self.with_object(f)?;
                        self.host.set(h, name, &a, v)
                    }
                    _ => Err(VbaError::new(13, "Type mismatch")),
                }
            }
            _ => Err(VbaError::new(13, "Type mismatch")),
        }
    }

    fn with_object(&self, f: &Frame) -> Res<Handle> {
        match f.with.last() {
            Some(Value::Obj(h)) => Ok(*h),
            _ => Err(VbaError::new(91, "Object variable or With block variable not set")),
        }
    }

    fn object_of(&mut self, f: &mut Frame, e: &Expr) -> Res<Handle> {
        match self.eval(f, e)? {
            Value::Obj(h) => Ok(h),
            Value::Nothing => Err(VbaError::new(91, "Object variable or With block variable not set")),
            _ => Err(VbaError::new(424, "Object required")),
        }
    }

    /// `base.name(args)` where base may be a host object or a Collection.
    fn member_get(&mut self, f: &mut Frame, base: &Expr, name: &str, args: &[Value]) -> Res<Value> {
        match self.eval(f, base)? {
            Value::Obj(h) => self.host.get(h, name, args),
            Value::Coll(c) => self.collection_op(&c, name, args),
            Value::Nothing => Err(VbaError::new(91, "Object variable or With block variable not set")),
            _ => Err(VbaError::new(424, "Object required")),
        }
    }

    fn collection_op(&mut self, c: &Rc<RefCell<Vec<Value>>>, name: &str, args: &[Value]) -> Res<Value> {
        match name {
            "add" => {
                let v = args.first().cloned().ok_or_else(|| VbaError::new(449, "Argument not optional"))?;
                c.borrow_mut().push(v);
                Ok(Value::Empty)
            }
            "count" => Ok(Value::Int(c.borrow().len() as i64)),
            "item" | "" => {
                let i = args.first().ok_or_else(|| VbaError::new(449, "Argument not optional"))?.to_i64()?;
                let c = c.borrow();
                c.get((i - 1).max(-1) as usize).cloned().filter(|_| i >= 1).ok_or_else(|| VbaError::new(9, "Subscript out of range"))
            }
            "remove" => {
                let i = args.first().ok_or_else(|| VbaError::new(449, "Argument not optional"))?.to_i64()?;
                let mut c = c.borrow_mut();
                if i < 1 || i as usize > c.len() {
                    return Err(VbaError::new(9, "Subscript out of range"));
                }
                c.remove(i as usize - 1);
                Ok(Value::Empty)
            }
            _ => Err(VbaError::unsupported(name)),
        }
    }

    // ------------------------------------------------------------------ expressions
    fn eval_args(&mut self, f: &mut Frame, args: &[Expr]) -> Res<Vec<Value>> {
        args.iter().map(|a| self.eval(f, a)).collect()
    }

    /// A call used as a statement: the result is dropped.
    fn eval_call(&mut self, f: &mut Frame, e: &Expr) -> Res<Value> {
        self.eval(f, e)
    }

    fn eval(&mut self, f: &mut Frame, e: &Expr) -> Res<Value> {
        self.tick()?;
        match e {
            Expr::Lit(v) => Ok(v.clone()),
            Expr::Neg(x) => match self.eval(f, x)? {
                Value::Int(i) => Ok(Value::Int(-i)),
                v => Ok(Value::Double(-v.to_f64()?)),
            },
            Expr::Paren(x) => self.eval(f, x),
            Expr::Not(x) => match self.eval(f, x)? {
                Value::Bool(b) => Ok(Value::Bool(!b)),
                v => Ok(Value::Int(!v.to_i64()?)),
            },
            Expr::Bin(op, a, b) => {
                let av = self.eval(f, a)?;
                let bv = self.eval(f, b)?;
                builtins::binary(*op, &av, &bv)
            }
            Expr::New(t) if t == "collection" => Ok(Value::Coll(Rc::new(RefCell::new(vec![])))),
            Expr::New(t) => Err(VbaError::new(429, format!("ActiveX component can't create object: {t}"))),
            Expr::WithMember(n) => {
                let h = self.with_object(f)?;
                self.host.get(h, n, &[])
            }
            Expr::Name(n) => self.name_value(f, n, &[]),
            Expr::Member(base, name) => {
                // the Err object
                if let Expr::Name(b) = &**base {
                    if b == "err" && self.get_var(f, "err").is_none() {
                        return self.err_method(name, &[]);
                    }
                }
                if let Some((mi, pi)) = self.module_proc(f, base, name) {
                    return self.call_proc(mi, pi, vec![]);
                }
                self.member_get(f, base, name, &[])
            }
            Expr::Index(base, args) => {
                let a = self.eval_args(f, args)?;
                match &**base {
                    Expr::Name(n) => {
                        self.out.clear();
                        let r = self.name_value(f, n, &a)?;
                        let outs = std::mem::take(&mut self.out);
                        self.write_back(f, args, outs);
                        Ok(r)
                    }
                    Expr::Member(b, name) => {
                        if let Some((mi, pi)) = self.module_proc(f, b, name) {
                            self.out.clear();
                            let r = self.call_proc(mi, pi, a)?;
                            let outs = std::mem::take(&mut self.out);
                            self.write_back(f, args, outs);
                            return Ok(r);
                        }
                        if let Expr::Name(bn) = &**b {
                            if bn == "err" && self.get_var(f, "err").is_none() {
                                return self.err_method(name, &a);
                            }
                        }
                        let _ = self.host.take_outputs();
                        let r = self.member_get(f, b, name, &a)?;
                        let outs = self.host.take_outputs();
                        self.write_back(f, args, outs);
                        Ok(r)
                    }
                    Expr::WithMember(name) => {
                        let h = self.with_object(f)?;
                        let r = self.host.get(h, name, &a)?;
                        let outs = self.host.take_outputs();
                        self.write_back(f, args, outs);
                        Ok(r)
                    }
                    other => {
                        // an index applied to a value (`f(x)(1)`)
                        let v = self.eval(f, other)?;
                        self.index_value(v, &a)
                    }
                }
            }
        }
    }

    /// Give ByRef results back to the variables the call's arguments name.
    fn write_back(&mut self, f: &mut Frame, args: &[Expr], outs: Vec<Option<Value>>) {
        for (i, o) in outs.into_iter().enumerate() {
            let (Some(v), Some(e)) = (o, args.get(i)) else { continue };
            if let Expr::Name(n) = e {
                if self.get_var(f, n).is_some() {
                    let _ = self.assign(f, e, v);
                }
            }
        }
    }

    /// `Module.Proc(args)`: a procedure of another module, called by its module's name.
    fn module_proc(&mut self, f: &mut Frame, base: &Expr, name: &str) -> Option<(usize, usize)> {
        let Expr::Name(b) = base else { return None };
        if self.get_var(f, b).is_some() {
            return None;
        }
        self.find_proc(Some(b), name)
    }

    fn index_value(&mut self, v: Value, a: &[Value]) -> Res<Value> {
        match v {
            Value::Array(arr) => {
                let i = a.first().ok_or_else(|| VbaError::new(9, "Subscript out of range"))?.to_i64()?;
                let arr = arr.borrow();
                let k = i - arr.0;
                if k < 0 || k as usize >= arr.1.len() {
                    return Err(VbaError::new(9, "Subscript out of range"));
                }
                Ok(arr.1[k as usize].clone())
            }
            Value::Obj(h) => self.host.get(h, "", a),
            Value::Coll(c) => self.collection_op(&c, "", a),
            _ => Err(VbaError::new(13, "Type mismatch")),
        }
    }

    fn err_member(&mut self, name: &str) -> Res<Value> {
        match name {
            "number" => Ok(Value::Int(self.err.0 as i64)),
            "description" => Ok(Value::Str(self.err.1.clone())),
            "source" => Ok(Value::Str(String::new())),
            _ => Err(VbaError::unsupported(name)),
        }
    }

    fn err_method(&mut self, name: &str, a: &[Value]) -> Res<Value> {
        match name {
            "clear" => {
                self.err = (0, String::new());
                Ok(Value::Empty)
            }
            "raise" => {
                let n = a.first().map(|v| v.to_i64()).transpose()?.unwrap_or(0) as i32;
                let d = a.get(2).map(|v| v.to_str()).transpose()?.unwrap_or_default();
                Err(VbaError::new(n, d))
            }
            _ => self.err_member(name),
        }
    }

    /// A name used as a value or called with arguments: a variable, a procedure, a built-in, or a global of
    /// the host.
    fn name_value(&mut self, f: &mut Frame, n: &str, args: &[Value]) -> Res<Value> {
        if let Some(v) = self.get_var(f, n) {
            if args.is_empty() {
                return Ok(v);
            }
            // a call of the function whose own name is its result variable (`Fact = n * Fact(n - 1)`)
            if matches!(v, Value::Array(_) | Value::Obj(_) | Value::Coll(_)) {
                return self.index_value(v, args);
            }
        }
        if n == "err" {
            return Ok(Value::Empty);
        }
        if let Some((mi, pi)) = self.find_proc(None, n) {
            return self.call_proc(mi, pi, args.to_vec());
        }
        match n {
            "msgbox" => {
                let prompt = args.first().map(|v| v.to_str()).transpose()?.unwrap_or_default();
                let buttons = args.get(1).map(|v| v.to_i64()).transpose()?.unwrap_or(0);
                let title = args.get(2).map(|v| v.to_str()).transpose()?.unwrap_or_else(|| "CorelDRAW".into());
                return Ok(Value::Int(self.host.msgbox(&prompt, buttons, &title)));
            }
            "getsetting" | "savesetting" | "deletesetting" => {
                let s = |i: usize| args.get(i).map(|v| v.to_str()).transpose();
                let (app, sec, key) = (s(0)?.unwrap_or_default(), s(1)?, s(2)?);
                return Ok(match n {
                    "getsetting" => Value::Str(self.host.get_setting(&app, &sec.unwrap_or_default(), &key.unwrap_or_default(), &s(3)?.unwrap_or_default())),
                    "savesetting" => {
                        self.host.save_setting(&app, &sec.unwrap_or_default(), &key.unwrap_or_default(), &s(3)?.unwrap_or_default());
                        Value::Empty
                    }
                    _ => {
                        self.host.delete_setting(&app, sec.as_deref(), key.as_deref());
                        Value::Empty
                    }
                });
            }
            "inputbox" => {
                let prompt = args.first().map(|v| v.to_str()).transpose()?.unwrap_or_default();
                let title = args.get(1).map(|v| v.to_str()).transpose()?.unwrap_or_default();
                let def = args.get(2).map(|v| v.to_str()).transpose()?.unwrap_or_default();
                return Ok(Value::Str(self.host.input_box(&prompt, &title, &def).unwrap_or_default()));
            }
            _ => {}
        }
        if let Some(r) = builtins::call(n, args) {
            return r;
        }
        match self.host.global(n)? {
            Some(v) if args.is_empty() => Ok(v),
            Some(v) => self.index_value(v, args),
            None => Err(VbaError::new(35, format!("Sub or Function not defined: {n}"))),
        }
    }
}
