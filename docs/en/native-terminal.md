# Native terminal (@terminal)

[Português (Brasil)](../pt-br/native-terminal.md)

Access real stdout and stderr terminals using a small class API. It supports TTY detection, native terminal dimensions, 256 colors / RGB, text styles, cursor control and clearing. The host uses the native OS console; on Windows the color adapter enables ANSI where available and adapts legacy console colors.

```mikasa
import { Terminal } from @terminal
func main() {
    term = Terminal::stdout()
    if term.isTTY() {
        println(term.width())
        println(term.height())
    }
    term.styled("Ready",46,-1,1)
    term.writeLine("")
    term.rgb("Mikasa",255,90,100,8)
    term.writeLine("")
    err = Terminal::stderr()
    err.writeLine("A diagnostic")
    return
}
```

Run through `mikasa run --services main.mika`, explicit VM, or the Rust backend; the JIT uses the same host ABI when enabled. Freestanding AOT does not implement these host services.

## Terminal methods

| Method | Behavior |
| --- | --- |
| `stdout(), stderr()` (static) | Select output stream. |
| `isTTY(), supportsColor()` | Actual TTY and color policy (NO_COLOR, TERM=dumb, CLICOLOR=0 respected). |
| `width(), height()` | Native console rows/columns; 0 if redirected or unavailable. |
| `write(text), writeLine(text)` | Safe plain text, optionally newline; quotes control characters other than tab/newline. |
| `styled(text,fg,bg,flags)` | ANSI 256-color foreground/background, -1 default, 0–255 palette. |
| `rgb(text,r,g,b,flags)` | RGB foreground (0–255 channels). |
| `clear(), clearLine(), reset()` | Clear display / current line or reset ANSI attributes. |
| `cursorTo(row,column)` | Absolute position, one-based, 1–65535. |
| `cursorMove(dx,dy)` | Relative signed movement, positive right/down; ±65535. |
| `hideCursor(), showCursor()` | Cursor visibility. Pair changes explicitly. |
| `saveCursor(), restoreCursor()` | Save / restore position where ANSI supported. |
| `flush()` | Flush selected stream. |

Style flags: 1 bold, 2 dim, 4 italic, 8 underline, 16 reverse, 32 strikethrough; combine by addition. Every styled write resets attributes at the end. RGB maps to the nearest available color on legacy Windows consoles. Cursor/clear operations are no-ops on pipes, dumb terminals and consoles without ANSI cursor support. A pipe never receives escape sequences; styled/rgb retain safe text. Text is limited to 64 KiB per write. Write/control methods return 0 on success or no-op, -1 invalid, -5 host I/O error, -9 length limit.

## Colors, composition and TUI

```mikasa
import { Terminal, Color, Style } from @terminal
func main() {
    term = Terminal::stdout()
    accent = Color::rgb(77,180,255)
    background = Color::palette(236)
    style = Style::of(accent,background,1)
    term.paint(" Ready ",style)
    term.writeLine("")
    saved = Style::success()
    term.paint("Saved!",saved)
    term.writeLine("")
    term.boxText("Mikasa\nNative terminal",24)
    term.table("Name\tStatus\nMikasa\tReady",28)
    term.progress(7,10,20)
}
```

`Color.rgb(r,g,b)` accepts 0–255 per channel, `Color.palette(index)`
accepts ANSI colors 0–255, and `Color.defaultColor()` restores the default.
Presets: `black()`, `red()`, `green()`, `yellow()`, `blue()`, `magenta()`,
`cyan()`, `white()`, `gray()`, `orange()`, `pink()`, `purple()`.
`valid()`, `code()`, `redValue()`, `greenValue()`, `blueValue()` inspect
values; channel accessors return -1 for palette/default colors, not simulated RGB.
`Style.plain()`, `success()`, `warning()`, and `error()` are reusable
presets. `fg(color)`, `bg(color)`, `bold()`, `dim()`, `italic()`,
`underline()`, `reverse()`, `strike()` return new styles; bind the
returned style to a new binding. `Style::of(fg,bg,flags)` and `Style::text(color)` offer a one-call shortcut. `paint` supports RGB foreground and background,
independent 256-color palette and styles without escape leakage.

`boxText(text,width)` fits text lines into a Unicode frame; `table(rows,width)`
takes newline-separated rows and tab-separated columns (first row is header).
These widgets truncate long cells rather than overflow; display widths account
for wide characters. `progress(current,total,width)` draws a bounded progress
bar with its exact integer percentage. Widgets remain readable in pipes.

## Interactive color picker and menus

```mikasa
import { Terminal, Color, Style, Key } from @terminal
func main() {
    term = Terminal::stdout()
    if term.isTTY() {
        index = term.menu("Build\nTest\nQuit",0,30000)
        println(index)
        initial = Color::rgb(90,160,255)
        selected = term.pickColor(initial,30000)
        if selected.valid() {
            base = Style::plain()
            style = base.bg(selected)
            term.paint("Selected color",style)
            term.writeLine("")
        }
        key = term.readKey(1000)
        println(key == Key::enter())
    }
}
```

Menus select zero-based indices with ↑/↓, Enter, Esc; up to 20 rows.
The RGB picker adjusts the active channel with ←/→, moves across R/G/B
with ↑/↓ or Tab, and returns a real RGB Color on Enter. Escape or Ctrl+C
cancels. Key events return Unicode code points for characters or the `Key`
presets `up()`, `down()`, `left()`, `right()`, `enter()`, `escape()`,
`backspace()`, `tab()`. Timeouts are 1–300000 ms; -6 cancelled,
-7 terminal unavailable, -8 timeout, -5 I/O, -1 invalid arguments.
`pickColor` returns an invalid Color on error (inspect its code; -2 invalid
arguments). The interactive operations require an actual input and output TTY;
menus/picker also require ANSI cursor capability. They open a scoped alternate
screen, restore it and cursor visibility when done, and restore raw input mode
on return or unwind. No mouse, GUI popup, or guarantee after forced process
termination. With NO_COLOR the picker displays numeric RGB/hex instead of
colored preview. The hosted AOT terminal belongs to the broker's host console,
including when the PE/ELF guest itself has a pipe.
