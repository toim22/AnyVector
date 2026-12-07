//! InputBox: the system's own input dialog (the one VBA's InputBox shows), through the Windows scripting host.
//! The prompt, title and default go in environment variables, never in the command text.

/// The text typed, None if the box was cancelled (or left empty: VBA cannot tell the two apart).
pub fn ask(prompt: &str, title: &str, default: &str) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script = "[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding $false; Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.Interaction]::InputBox($env:AV_PROMPT,$env:AV_TITLE,$env:AV_DEFAULT)";
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", script]).env("AV_PROMPT", prompt).env("AV_TITLE", title).env("AV_DEFAULT", default).creation_flags(0x0800_0000).output().ok()?;
        let t = String::from_utf8_lossy(&out.stdout).trim_start_matches('\u{feff}').strip_suffix("\r\n").unwrap_or("").to_string();
        (!t.is_empty()).then_some(t)
    }
    #[cfg(not(windows))]
    {
        let _ = (prompt, title, default);
        None
    }
}
