# Native terminal (@terminal)

[Português (Brasil)](../pt-br/native-terminal.md)

Access real stdout and stderr terminals using a small class API. It supports TTY detection, native terminal dimensions, 256 colors / RGB, text styles, cursor control and clearing. The host uses the native OS console; on Windows the color adapter enables ANSI where available and adapts legacy console colors.

```mikasa
import { Terminal } from @terminal
func main() {
    term = Terminal::stdout()
    if term.is_tty() {
        println(term.width())
        println(term.height())
    }
    term.styled("Ready",46,-1,1)
    term.write_line("")
    term.rgb("Mikasa",255,90,100,8)
    term.write_line("")
    err = Terminal::stderr()
    err.write_line("A diagnostic")
    return
}
```

Run through `mikasa run --services main.mika`, explicit VM, or the Rust backend; the JIT uses the same host ABI when enabled. Freestanding AOT does not implement these host services.

## Terminal methods

| Method | Behavior |
| --- | --- |
| `stdout(), stderr()` (static) | Select output stream. |
| `is_tty(), supports_color()` | Actual TTY and color policy (NO_COLOR, TERM=dumb, CLICOLOR=0 respected). |
| `width(), height()` | Native console rows/columns; 0 if redirected or unavailable. |
| `write(text), write_line(text)` | Safe plain text, optionally newline; quotes control characters other than tab/newline. |
| `styled(text,fg,bg,flags)` | Foreground/background: -1 default, 0–255 ANSI palette, or `0x1000000 + RRGGBB` for RGB. |
| `rgb(text,r,g,b,flags)` | RGB foreground (0–255 channels). |
| `clear(), clear_line(), reset()` | Clear display / current line or reset ANSI attributes. |
| `cursor_to(row,column)` | Absolute position, one-based, 1–65535. |
| `cursor_move(dx,dy)` | Relative signed movement, positive right/down; ±65535. |
| `hide_cursor(), show_cursor()` | Cursor visibility. Pair changes explicitly. |
| `save_cursor(), restore_cursor()` | Save / restore position where ANSI supported. |
| `alternate_screen(), main_screen()` | Full-screen apps: switch to the alternate screen (no scrollback) and back. |
| `begin_frame(), end_frame()` | Hold output and send it as one write; a frame that clears the screen resends only the rows that changed, and an unchanged one nothing. |
| `enable_mouse(), disable_mouse()` | Mouse in `read_key`: `0x2000000 + kind*1000000 + row*1000 + column` (from 1); kind 1 move, 2 left, 3 right, 4 wheel up, 5 wheel down, 6 left release. |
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
    term.write_line("")
    saved = Style::success()
    term.paint("Saved!",saved)
    term.write_line("")
    term.box_text("Mikasa\nNative terminal",24)
    term.table("Name\tStatus\nMikasa\tReady",28)
    term.progress(7,10,20)
}
```

`Color.rgb(r,g,b)` accepts 0–255 per channel, `Color.palette(index)`
accepts ANSI colors 0–255, and `Color.default_color()` restores the default.
Presets: `black()`, `red()`, `green()`, `yellow()`, `blue()`, `magenta()`,
`cyan()`, `white()`, `gray()`, `orange()`, `pink()`, `purple()`.
`valid()`, `code()`, `red_value()`, `green_value()`, `blue_value()` inspect
values; channel accessors return -1 for palette/default colors, not simulated RGB.
`Style.plain()`, `success()`, `warning()`, and `error()` are reusable
presets. `fg(color)`, `bg(color)`, `bold()`, `dim()`, `italic()`,
`underline()`, `reverse()`, `strike()` return new styles; bind the
returned style to a new binding. `Style::of(fg,bg,flags)` and `Style::text(color)` offer a one-call shortcut. `paint` supports RGB foreground and background,
independent 256-color palette and styles without escape leakage.

`box_text(text,width)` fits text lines into a Unicode frame; `table(rows,width)`
takes newline-separated rows and tab-separated columns (first row is header).
These widgets truncate long cells rather than overflow; display widths account
for wide characters. `progress(current,total,width)` draws a bounded progress
bar with its exact integer percentage. Widgets remain readable in pipes.

## Interactive color picker and menus

```mikasa
import { Terminal, Color, Style, Key } from @terminal
func main() {
    term = Terminal::stdout()
    if term.is_tty() {
        index = term.menu("Build\nTest\nQuit",0,30000)
        println(index)
        initial = Color::rgb(90,160,255)
        selected = term.pick_color(initial,30000)
        if selected.valid() {
            base = Style::plain()
            style = base.bg(selected)
            term.paint("Selected color",style)
            term.write_line("")
        }
        key = term.read_key(1000)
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
`pick_color` returns an invalid Color on error (inspect its code; -2 invalid
arguments). The interactive operations require an actual input and output TTY;
menus/picker also require ANSI cursor capability. They open a scoped alternate
screen, restore it and cursor visibility when done, and restore raw input mode
on return or unwind. No mouse, GUI popup, or guarantee after forced process
termination. With NO_COLOR the picker displays numeric RGB/hex instead of
colored preview. The hosted AOT terminal belongs to the broker's host console,
including when the PE/ELF guest itself has a pipe.

## Complete TUI dashboard (runnable example)

A release dashboard with an RGB header, status, table, progress bar, framed notice and keyboard input. The values are **demonstration data**; the example does not run builds or processes. It uses only `@terminal` classes and keeps safe text when its output is redirected.

![Mikasa release dashboard with a 75% progress bar, four-stage table, framed next action and Enter-key confirmation](https://liy77.github.io/mikasa/assets/terminal-dashboard.png)

**Actual capture:** ANSI output from an isolated 76 × 24-cell Linux PTY, produced by Mikasa's generated Rust backend and faithfully rendered to PNG. Enter was injected into that PTY; the program confirmed its exit and restored the original terminal mode. Default terminal background may vary with your theme. Select the image to open the full-size capture.

Run [terminal_dashboard.mika](../../examples/native/terminal_dashboard.mika):

```sh
mikasa run --services examples/native/terminal_dashboard.mika
```

```mikasa
import { Terminal, Color, Style, Key } from @terminal

func main() {
    term = Terminal::stdout()
    white = Color::rgb(235,242,255)
    navy = Color::rgb(34,55,87)
    cyan = Color::rgb(115,212,255)
    muted = Color::rgb(145,165,190)
    green = Color::rgb(111,223,168)
    default_bg = Color::default_color()
    banner = Style::of(white,navy,1)
    accent = Style::of(cyan,default_bg,1)
    subtle = Style::text(muted)
    success = Style::of(green,default_bg,1)

    term.paint("  MIKASA  /  RELEASE CONSOLE                                    DEMO  ",banner)
    term.write_line("")
    term.paint("  STATUS  ",subtle)
    term.paint("READY",success)
    term.paint("     PROFILE  ",subtle)
    term.paint("NATIVE TERMINAL",accent)
    term.write_line("")
    term.write_line("")

    term.paint("  BUILD PIPELINE",accent)
    term.write_line("")
    term.table(" STAGE\t RESULT\t ELAPSED\n Check\t PASS\t 0.4 s\n Compile\t PASS\t 1.2 s\n Test\t PASS\t 0.8 s\n Package\t QUEUED\t --",70)
    term.write_line("")
    term.paint("  PROGRESS      ",subtle)
    term.progress(3,4,48)
    term.write_line("")
    term.box_text("NEXT ACTION: package release artifact\nDemo values only; no processes are executed.",70)
    term.write_line("")

    if term.is_tty() {
        term.paint("  [ENTER] ",accent)
        term.paint("close preview   ",subtle)
        term.paint("[ESC] ",accent)
        term.paint("cancel",subtle)
        term.write_line("")
        term.flush()
        key = term.read_key(8000)
        if key == Key::enter() { term.paint("  Session complete.",success); }
        else if key == Key::escape() { term.paint("  Session cancelled.",subtle); }
        else { term.paint("  Preview closed.",subtle); }
        term.write_line("")
    } else {
        term.write_line("  Preview complete (non-interactive).")
    }
    term.flush()
    return
}
```

Validated: `mikasa check`, VM, ownership-checked VM and hosted PE AOT produced identical redirected output. Generated Rust compiled and ran in a real Linux PTY with RGB, a table, a 75% progress bar and Enter. This capture is not a performance measurement; table timings are example data. To reproduce the image after compiling the Rust backend, run `scripts/capture-terminal-dashboard.py` on Linux/WSL with the generated executable and an installed Chromium. The script saves the exact ANSI bytes, reconstructed HTML and an optional PNG without changing the user's terminal.

### Style composition

`Style.valid()` checks colors and flags; `style.has(bit)` checks one
of flags 1, 2, 4, 8, 16 or 32; `style.without(bit)` removes it from a
new value without changing the original. `Terminal.paint_line(text,style)`
prints styled text followed by a newline. `Terminal.rule(width,style)`
prints a 1–240-column ASCII hyphen rule. Invalid styles fail explicitly;
redirected streams receive no ANSI escapes.

`read_key` reports Ctrl+A..Ctrl+Z as 1..26 (Ctrl+C is -6).
`Key` also names home, end, page_up, page_down and delete.
While the mouse is enabled, `read_key` also reports F1..F24 as 0x110010+n and chords: a special key plus 0x200000 (Shift), 0x400000 (Alt), 0x800000 (Ctrl); Ctrl+Space is 0x800020, Ctrl+/ is 0x80002F Ctrl+Shift+letter is 0x200000+1..26 and Alt+letter is 0x400000 plus the lowercase letter.

## Reusing drawn rows

Inside a frame, `term.reuse(key)` appends what was drawn under `key` before and returns `1`; otherwise it returns `0`, and `term.keep()` remembers what is drawn next. The key must name everything that changes the bytes, including the position.

`term.reuse_at(key, row)` does the same for a drawing that may move: leave the row out of the key and pass the row where it starts now.
