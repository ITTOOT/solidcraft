# ittoot-io

The IO builder core of the ITTOOT bridge. It reads IO tables and circuit diagrams (scanned or text), cross-checks them, names the signals and writes IO lists for PLC makers.

It has no UI and makes no operating-system calls: the words come from an OCR engine the caller provides (the app uses Windows' own).

## Public API

- `model`: what the builder works on, one point per terminal of an IO module, with where each fact came from. Re-exported at the root: `Address`, `Edit`, `IoKind`, `IoPoint`, `IoSet`, `Source`, `Status` and `apply_edits`.
- `ocr`: words with boxes, as an OCR engine reports them.
- `pdf`: the page images of a scanned PDF (one CCITT Group 4 image per page).
- `bitmap`: a 1-bit page image, decoded from the scan's CCITT Group 4 data.
- `grid`: the table rules found in a page image, and the tables they make.
- `table`: reads an IO table page (module columns, then eight terminal rows) into IO points.
- `sheet`: reads a circuit-diagram sheet, where the IO addresses are shown and the device tags beside each.
- `xref`: cross-checks the IO table against the circuit diagram and against itself. It sets a status and never changes a description.
- `naming`: signal names from the words in a drawing (a case, a prefix, up to two postfixes).
- `export`: IO lists in the layouts PLC makers' software imports.
