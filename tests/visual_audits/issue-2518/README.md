# Prefixed workbook and shared-string reproduction

Evidence for #2518. `control.xlsx` uses the default SpreadsheetML namespace in
every part. `prefixed-workbook.xlsx` binds the same URI to `x` and prefixes the
elements of `xl/workbook.xml`; `prefixed-shared-strings.xlsx` does the same to
`xl/sharedStrings.xml`. Expanded element names, attributes and text are
identical, and every other ZIP part is byte-identical to the control.

Excel for Mac and Excel for Windows print all three alike: `Row N text` and
`N*10` on three rows. Before the fix the converter reported success but printed
a blank page for the prefixed workbook part, whose dependency reader matched
the literal `sheet` spelling, and only the numbers for the prefixed
shared-string part, whose reader matched `sst`. The worksheet reader already
resolved prefixes (#1803); the fix routes these two parts through the same
adapter.
