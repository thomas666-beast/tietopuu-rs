# Tietopuu format, version 1

Media type: `application/vnd.tietopuu; version=1`. File extension: `.tietopuu`. Encoding: UTF-8.

## Document
- First line: `tietopuu 1`. Then zero or more entries.
- Indentation: spaces only, multiples of 2. A block is exactly 2 deeper than its parent. Tabs are an error.
- Blank lines are ignored. `#` outside a string starts a comment to end of line.
- Limits: nesting depth 64, document 8 MB, numbers up to 64 characters.

## Entry
`key type value...`, separated by one or more spaces.
- key: `[A-Za-z_][A-Za-z0-9_-]*`, unique within its group.
- type: `str int float bool any dict`, or a list form `str[] int[] float[] bool[] any[] dict[]`.

## Values
- str: single quotes. Escapes: `\\ \' \n \r \t \uXXXX` (no surrogates). Raw control characters are an error.
- int: `-?(0|[1-9][0-9]*)`. float: JSON number grammar; an int literal is accepted and read as float.
- bool: `true` or `false`. No other spellings.
- null: allowed for any single (non-list) value and as an item of `any[]`.
- any: one str, number, bool or null; type follows the value. Never a dict.
- Scalar types take exactly one value. List types take zero or more values on the same line.
- dict: an indented block of entries, or `{}` (empty), or `null`.
- dict[]: items on following lines, each `@` followed by an indented block, or `@ {}`. No items means an empty list.
- No lists of lists, no dicts inside `any[]`.

## Errors
Any violation is an error. Messages start with `line N:` when a line is known. The shared tests compare only N (0 when no line applies).
