# AnyVector 0.2.0 for Linux (beta)

This is a large update: it fixes most of the bugs reported since the last version, many older ones that lost work,
and adds several tools you asked for.

## New

- **Send to Cutter** (File menu) sends the drawing to a vinyl cutter or plotter (#169). It has not been tried on every
  machine: please report how yours does.
- **Extrude** has handles for depth, vanishing point and rotation on the drawing, and can be broken apart (#184).
- **Toggle View, Quick Dimensions, Divide Rectangle and eight Distribute commands** (#128). The status bar also shows
  the area and the outline length of the selection.
- **Three templates**: gift voucher, folded card and four vouchers, in File ▸ New from Template (#195).
- **CorelDRAW X5 and later (experimental)** in Save As ▸ Version writes a `.cdr` in CorelDRAW's own format (#197).
  Choose it there; the normal `.cdr` is still AnyVector's own. We could not try it in CorelDRAW.
- **Esperanto** is a new language, chosen in Options (#173).
- **Older graphics cards**: when the card can't be used, AnyVector tries OpenGL and then draws without it (#168).

## Fixed

- **Work no longer gets lost.** Closing asks about unsaved work also in the full-screen preview and while minimized.
  Export, Publish to PDF and Send To ask before they replace a file. Changes in Document Properties count as changes.
  Drawings with the same name have a backup each. The Script Editor asks about an unsaved script. Drawings with many
  groups inside one another open again.
- **Typed values stay.** A click on the drawing before Enter keeps what you typed, for the object you typed it for.
  Decimals in millimeters are kept, a decimal comma works everywhere, and Escape closes an open list, not its dialog.
- **Blends** keep true curves, no longer shrink or lean, and keep the order of the objects (#167, #185).
- **Contours** work on groups and words, without spikes (#183).
- **Guidelines** show their settings when selected, and can stand at any angle (#176, #190). **Drawing scale** and the
  **Dimension tool** were corrected (#179, #180).
- **Interactive Fill** has its second color and its angle (#178), **Add Perspective** shows its grid and handles (#189),
  and lenses with transparency are drawn right (#186).
- **PowerClip**: coloring one no longer recolors the objects inside it (#188).
- **Text**: spacing and size of single letters, fonts found by typing their name, and an outline of its own (#187).
- **Narrow windows**: a "»" button shows the items of the bars that don't fit (#182).
- **Templates** come from the folder set in File Locations (#175).
- **Front Minus Back and Back Minus Front** were revised (#177), and black comes first in the grays of the palette (#181).
- **Fonts**: Chinese, Japanese and Korean fonts are found (#191), and the font list previews on the drawing (#194).
- **Export**: the export window no longer opens blank (#192, #196). HPGL, DXF and the cutter follow the frame
  of a PowerClip and include dimension values and table texts. Symbols with transparency, a lens or blur no longer
  disappear, and wide shadows are no longer cut off.
- **SVG import** puts clip paths in the right place and size.
- **Speed and memory** with large drawings (#174).
- **Safety**: a file inside a drawing that could hold a program opens only after a question.
- Options that do nothing yet are now grey instead of pretending to work.

## Good to know

- Some old drawings can look a little different: contours on groups now show, and extrusions and blends are drawn more
  exactly.
