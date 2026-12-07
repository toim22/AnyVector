//! The syntax tree of a VBA module.

use super::value::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bin {
    Add,
    Sub,
    Mul,
    Div,
    IntDiv,
    Mod,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Is,
    Like,
    And,
    Or,
    Xor,
    Eqv,
    Imp,
}

#[derive(Clone, Debug)]
pub enum Expr {
    Lit(Value),
    /// A name (lower-cased).
    Name(String),
    /// `a.b`
    Member(Box<Expr>, String),
    /// `.b` inside With
    WithMember(String),
    /// `f(args)`: a call, an index, or the default member of an object
    Index(Box<Expr>, Vec<Expr>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Bin(Bin, Box<Expr>, Box<Expr>),
    /// `(x)` or `ByVal x` as a call argument: a copy, not the variable itself
    Paren(Box<Expr>),
    /// `New X`
    New(String),
}

#[derive(Clone, Debug)]
pub struct DimItem {
    pub name: String,
    pub ty: Option<String>,
    /// array bounds: (lower, upper) expressions
    pub dims: Vec<(Option<Expr>, Expr)>,
    pub array: bool,
    /// `As New Type`
    pub new: bool,
}

#[derive(Clone, Debug)]
pub enum CaseTest {
    Value(Expr),
    Range(Expr, Expr),
    Is(Bin, Expr),
}

#[derive(Clone, Debug)]
pub enum OnError {
    ResumeNext,
    Goto0,
    Label(String),
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub line: usize,
    pub kind: StmtKind,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Dim(Vec<DimItem>),
    Const(Vec<(String, Expr)>),
    ReDim(Vec<DimItem>, bool),
    Assign { target: Expr, value: Expr, set: bool },
    Call(Expr),
    If { branches: Vec<(Expr, Vec<Stmt>)>, otherwise: Vec<Stmt> },
    For { var: String, from: Expr, to: Expr, step: Option<Expr>, body: Vec<Stmt> },
    ForEach { var: String, coll: Expr, body: Vec<Stmt> },
    /// `Do [While|Until c] ... Loop [While|Until c]`: (until?, condition) before and after
    Do { pre: Option<(bool, Expr)>, post: Option<(bool, Expr)>, body: Vec<Stmt> },
    Select { expr: Expr, cases: Vec<(Vec<CaseTest>, Vec<Stmt>)>, otherwise: Vec<Stmt> },
    With(Expr, Vec<Stmt>),
    ExitSub,
    ExitFunction,
    ExitFor,
    ExitDo,
    OnError(OnError),
    Label(String),
    Goto(String),
    /// Declare, Open, Shell and the like: not allowed
    Forbidden(String),
    Nop,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub by_val: bool,
    pub optional: bool,
    pub param_array: bool,
    pub ty: Option<String>,
    pub default: Option<Expr>,
}

#[derive(Clone, Debug)]
pub struct Proc {
    pub name: String,
    pub is_function: bool,
    pub public: bool,
    /// a Property Get/Let/Set
    pub property: bool,
    pub params: Vec<Param>,
    pub ret: Option<String>,
    pub body: Vec<Stmt>,
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ModuleAst {
    pub name: String,
    pub procs: Vec<Proc>,
    /// module-level variables and constants, run when the module is first used
    pub decls: Vec<Stmt>,
}
