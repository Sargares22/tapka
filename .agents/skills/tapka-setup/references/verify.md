# Verify without the person's eyes

Three sources, in this order. Wait two seconds after writing the settings file.

## 1. The log

`panel.log` beside `settings.json`. Read the lines written after your change:

| Line | Means |
|---|---|
| `settings: N items` | the file was read; N is the number of keys |
| `capsule: на капсуле: … \| индикаторы: …` | the names of the keys and of the meters on the capsule, as it was drawn; `-` for none. Compare with what you added |
| `settings: item K skipped: …` / `meter K skipped: …` / `docked K skipped: …` | entry K of that list is broken; the reason follows |
| `settings: invalid file, items unchanged: …` | the JSON does not parse; restore your backup at once |
| `path: <old> -> <new>` | Tapka repaired a path itself; fine |
| `capsule: hidden, a keyboard is attached` | the capsule is not on the screen (see below) |
| `dock: … goes back to its own place; left alone …` | a docked panel fights back; tell the person, offer to remove the entry |

The `на капсуле` line is Russian in any language of the panel. It is written only when it differs
from the one before, so take the latest one in the log, not only those after your change. A key
with `only_in` is on it only while its program is in front. A folded capsule writes none; a hidden
one still does, so the line does not say the capsule is on the screen.

No new line at all after a change means one of two things: Tapka read the file and nothing it
draws changed, because every entry you added was skipped (a reload that changes nothing logs
nothing, not even the skipped lines), or Tapka did not see the file at all: check the folder
(`settings.md`, "Which folder"). Check your entries against `settings.md` and the latest
`на капсуле` line.

## 2. The files

- A `file` meter: the file exists, its first line is one or two numbers, and it changed within the
  recipe's interval.
- A `program` meter: the target exists.

## 3. The person

The log names what is on the capsule, not what the meters show, and not whether the capsule is on
the screen. Ask once, at the end, only if you need to know that: "Under the keys, do you see N
meters, the first at X %?" If the capsule is folded, hidden from the tray, or a keyboard is
attached while "only without a keyboard" is on, the log and the files are the proof; tell the
person where to look once it is back.
