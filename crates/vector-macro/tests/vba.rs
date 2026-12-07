use vector_macro::vba::parse::parse_module;
use vector_macro::vba::value::{Res, Value, VbaError};
use vector_macro::vba::{Handle, Host, Interp};

/// A host with one object (handle 1) that has a `Count`, a `Name` and a method `Add`, and records MsgBox texts.
#[derive(Default)]
struct Mock {
    log: Vec<String>,
    total: f64,
}

impl Host for Mock {
    fn global(&mut self, name: &str) -> Res<Option<Value>> {
        Ok(match name {
            "thing" => Some(Value::Obj(1)),
            "nothingatall" => Some(Value::Nothing),
            _ => None,
        })
    }
    fn get(&mut self, obj: Handle, name: &str, args: &[Value]) -> Res<Value> {
        match (obj, name) {
            (1, "count") => Ok(Value::Int(3)),
            (1, "name") => Ok(Value::Str("Thing".into())),
            (1, "add") => {
                self.total += args.iter().map(|a| a.to_f64().unwrap_or(0.0)).sum::<f64>();
                Ok(Value::Double(self.total))
            }
            (1, "item") | (1, "") => Ok(Value::Obj(2)),
            (2, "value") => Ok(Value::Double(args.first().map_or(0.0, |a| a.to_f64().unwrap_or(0.0)) * 10.0)),
            _ => Err(VbaError::unsupported(name)),
        }
    }
    fn set(&mut self, _obj: Handle, name: &str, _args: &[Value], value: Value) -> Res<()> {
        self.log.push(format!("set {name}={}", value.to_str()?));
        Ok(())
    }
    fn items(&mut self, _obj: Handle) -> Res<Vec<Value>> {
        Ok(vec![Value::Int(1), Value::Int(2), Value::Int(3)])
    }
    fn msgbox(&mut self, prompt: &str, _b: i64, _t: &str) -> i64 {
        self.log.push(prompt.to_string());
        1
    }
    fn input_box(&mut self, _p: &str, _t: &str, d: &str) -> Option<String> {
        Some(d.to_string())
    }
}

fn run(src: &str) -> (Result<(), VbaError>, Mock) {
    let m = parse_module("M", src).expect("parse");
    let mut host = Mock::default();
    let r = {
        let mut it = Interp::new(&mut host, vec![m]);
        it.run(None, "Main")
    };
    (r, host)
}

fn log(src: &str) -> Vec<String> {
    let (r, h) = run(src);
    r.expect("run");
    h.log
}

#[test]
fn arithmetic_strings_and_loops() {
    let l = log(
        r#"
Sub Main()
    Dim i As Long, s As Double
    For i = 1 To 5
        s = s + i * 2
    Next i
    MsgBox "sum=" & s
    MsgBox 7 \ 2 & "," & 7 Mod 3 & "," & 2 ^ 10 & "," & 10 / 4
    MsgBox UCase(Left("hello", 3)) & Mid("abcdef", 2, 3) & Len("four")
    MsgBox InStr(1, "Photo-Paint", "PAINT", vbTextCompare) > 0
    Dim n As Integer
    n = 5.5
    MsgBox n & "|" & CInt(2.5) & "|" & CInt(3.5)
End Sub
"#,
    );
    assert_eq!(l, ["sum=30", "3,1,1024,2.5", "HELbcd4", "True", "6|2|4"]);
}

#[test]
fn control_flow_functions_and_arrays() {
    let l = log(
        r#"
Function Fact(n As Long) As Long
    If n <= 1 Then
        Fact = 1
    Else
        Fact = n * Fact(n - 1)
    End If
End Function

Sub Main()
    MsgBox "fact=" & Fact(5)
    Dim a(1 To 3) As String
    Dim k As Integer
    For k = 1 To 3: a(k) = "x" & k: Next k
    MsgBox Join(a, "-")
    Select Case 5
        Case 1 To 3
            MsgBox "low"
        Case Is > 4
            MsgBox "high"
        Case Else
            MsgBox "mid"
    End Select
    Dim n As Long
    Do While n < 10
        n = n + 3
        If n > 7 Then Exit Do
    Loop
    MsgBox "n=" & n
    Dim v
    For Each v In Array(4, 5)
        MsgBox "v" & v
    Next
End Sub
"#,
    );
    assert_eq!(l, ["fact=120", "x1-x2-x3", "high", "n=9", "v4", "v5"]);
}

#[test]
fn objects_with_default_members_and_with_blocks() {
    let l = log(
        r#"
Sub Main()
    Dim t As Object
    Set t = Thing
    MsgBox t.Name & t.Count
    MsgBox t.Item(1).Value(4) + t(2).Value(1)
    With t
        .Add 1, 2
        .Name = "x"
        MsgBox .Add(3)
    End With
    If NothingAtAll Is Nothing Then MsgBox "gone"
End Sub
"#,
    );
    assert_eq!(l, ["Thing3", "50", "set name=x", "6", "gone"]);
}

#[test]
fn on_error_resume_next_and_err_object() {
    let l = log(
        r#"
Sub Main()
    On Error Resume Next
    Dim x
    x = Thing.NoSuchMember
    MsgBox "after " & Err.Number
    Err.Clear
    MsgBox "cleared " & Err.Number
    On Error GoTo 0
End Sub
"#,
    );
    assert_eq!(l, ["after 438", "cleared 0"]);
    // without a handler the error stops the run, with its line
    let (r, _) = run("Sub Main()\n  Dim x\n  x = Thing.Nope\nEnd Sub\n");
    let e = r.unwrap_err();
    assert_eq!((e.number, e.line), (438, 3));
}

#[test]
fn on_error_goto_label() {
    let l = log(
        r#"
Sub Main()
    On Error GoTo Fail
    Dim x
    x = Thing.Nope
    MsgBox "not reached"
    Exit Sub
Fail:
    MsgBox "handled " & Err.Number
End Sub
"#,
    );
    assert_eq!(l, ["handled 438"]);
}

#[test]
fn or_does_not_short_circuit_and_nothing_checks() {
    // `sr Is Nothing Or sr.Count = 0` evaluates both sides, as VBA does
    let l = log("Sub Main()\n Dim sr As Object\n Set sr = Thing\n If sr Is Nothing Or sr.Count = 0 Then MsgBox \"no\" Else MsgBox \"yes\"\nEnd Sub\n");
    assert_eq!(l, ["yes"]);
}

#[test]
fn a_loop_that_never_ends_is_stopped() {
    let m = parse_module("M", "Sub Main()\n Do\n Loop\nEnd Sub\n").unwrap();
    let mut host = Mock::default();
    let mut it = Interp::new(&mut host, vec![m]);
    it.set_max_ops(10_000);
    let e = it.run(None, "Main").unwrap_err();
    assert_eq!(e.number, 9999);
}

#[test]
fn forbidden_statements_fail_and_do_not_run() {
    let (r, _) = run("Sub Main()\n Shell \"calc.exe\"\nEnd Sub\n");
    assert_eq!(r.unwrap_err().number, 70);
    let (r, _) = run("Sub Main()\n Kill \"C:\\x.txt\"\nEnd Sub\n");
    assert_eq!(r.unwrap_err().number, 70);
    let (r, _) = run("Sub Main()\n Dim o\n Set o = CreateObject(\"WScript.Shell\")\nEnd Sub\n");
    assert!(r.is_err());
}

#[test]
fn continuations_labels_and_attributes_parse() {
    let l = log(
        "Attribute VB_Name = \"X\"\nSub Main()\n    MsgBox \"a\" & _\n        \"b\" ' a comment\n    MsgBox \"it's\" : MsgBox 10#\nEnd Sub\n",
    );
    assert_eq!(l, ["ab", "it's", "10"]);
}

#[test]
fn byref_parameters_and_module_qualified_calls() {
    let src = "Sub Split(ByVal v As Double, ByRef a As Double, ByRef b As Double)
  a = v / 2
  b = v * 2
End Sub
Function Twice(x)
  Twice = x * 2
End Function
Sub Main()
  Dim p As Double, q As Double
  Split 10, p, q
  MsgBox p & \",\" & q
  MsgBox M.Twice(4) & \",\" & Twice(ByVal 5)
End Sub
";
    let (r, h) = run(src);
    r.unwrap();
    assert_eq!(h.log, vec!["5,20", "8,10"]);
}
