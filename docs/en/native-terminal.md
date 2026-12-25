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

The library provides output controls, not interactive raw-mode input, mouse or screen drawing. The hosted AOT terminal belongs to the broker's host console, including when the PE/ELF guest itself has a pipe. No universal terminal performance claim is made.
