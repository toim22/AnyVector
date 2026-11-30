# AnyVector 0.1.2 for Linux (beta)

This version fixes the freeze when tracing a bitmap and makes traced results much cleaner.

## Fixed

- **Tracing a bitmap no longer freezes AnyVector.** PowerTRACE, Quick Trace and Repeat Last Trace now
  trace in the background. The PowerTRACE dialog shows how far the trace is, and Quick Trace shows a
  small window with Cancel when it takes a while. Large pictures no longer slow the window down while
  they are selected.
- **Traced results are much cleaner.** Outlines keep their sharp corners and straight sides, and curves
  are smooth with few nodes. The colors come from the flat areas of the picture, so soft edges and
  JPEG noise no longer add colors of their own. Small pictures are enlarged before they are traced.
- **Detailed Logo keeps more detail than Logo** again.
- **GNOME's "Open with" lists AnyVector once** (the `.deb` package).
- **The document palette's hint no longer covers its arrows** in a narrow window.
