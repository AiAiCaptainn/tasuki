# Tasuki extension protocol, version 1

An extension is a program that puts items on Tasuki's bar. It can be
written in any language.

## Running

- The user adds the extension's program (and any arguments) on the
  Extensions page of Tasuki's settings. Tasuki starts it when Tasuki starts,
  or when it is added or turned on.
- Tasuki starts it without a console window, with its own folder as the
  working directory.
- If it exits or crashes, its items are removed and it is started again
  after a pause that grows with each failure (2 s, 10 s, 1 min, then every
  5 min). A run of 5 minutes or more resets the pause.
- When Tasuki closes, or the extension is turned off, Tasuki sends
  `shutdown`, closes standard input, and ends the process if it is still
  running a second later. Extensions are also ended if Tasuki itself
  crashes.
- Programs an extension starts are ended with Tasuki too. To start one that
  should live on, such as an editor or a browser, use Windows'
  `CREATE_BREAKAWAY_FROM_JOB` process creation flag (Tasuki 0.6 or later;
  before that, starting a program with this flag fails).

## Messages

Tasuki writes to the extension's **standard input**; the extension writes to
its **standard output**. Each message is one JSON object on one line, in
UTF-8, ending with `\n`. Every message has a `type`.

Ignore message types and fields you do not know: either side may add new
ones. Lines that are not JSON are logged by Tasuki and otherwise ignored.
Anything written to **standard error** goes to Tasuki's log (`tasuki.log` in
its data folder), which is the place for an extension's own diagnostics.

Flush standard output after each message, or Tasuki may not see it until
much later.

### From Tasuki

`hello`, sent once, first:

```json
{"type":"hello","protocol":1,"tasuki":"0.1.0"}
```

`click`, when the user clicks one of your items (`button` is `left` or
`right`):

```json
{"type":"click","item":"warnings","button":"left"}
```

After a click, until the user's next input, the extension (or a program it
starts) may bring a window to the front (Tasuki 0.6 or later). Windows
otherwise only flashes its taskbar button.

`shutdown`: exit soon.

```json
{"type":"shutdown"}
```

### From the extension

`hello` (optional): your name, shown in the settings window, and the
protocol version you were written for.

```json
{"type":"hello","protocol":1,"name":"System monitor"}
```

`set_item`: shows an item on the bar, or replaces the one with the same
`id`. `tooltip` is optional. `role` is optional: `normal` (default), `dim`
(grey) or `attention` (yellow). There is no red on Tasuki's bar. `outline` is
optional: a colour written as `"#RRGGBB"` for a thin line around the item, to
tell your items from the others (Tasuki 0.6 or later).

```json
{"type":"set_item","id":"warnings","text":"RAM, VRAM","tooltip":"Free RAM: 1.2 GB","role":"attention"}
```

`remove_item`:

```json
{"type":"remove_item","id":"warnings"}
```

Items appear on the right of the bar, left of the clock, in the order the
extensions are listed in the settings and then the order they were first
set. Keep texts short: when the items do not all fit, Tasuki shortens the
widest ones with "…" (0.6 or later), so put what matters most first and the
full text in the tooltip.

## Rust

The `tasuki-extension-api` crate has these messages as Rust types, with
`encode` and `decode` helpers.
