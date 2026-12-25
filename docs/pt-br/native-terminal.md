# Terminal nativo (@terminal)

[English](../en/native-terminal.md)

Acesse stdout e stderr reais por uma API de classe. Detecta TTY, dimensões do terminal, 256 cores / RGB, estilos, cursores e limpeza. Usa o console nativo do sistema. No Windows o adaptador habilita ANSI quando disponível e adapta as cores em consoles legados.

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

Execute com `mikasa run --services main.mika`, VM explícita ou backend Rust; o JIT opcional usa a mesma ABI de host. O AOT independente não inclui os serviços de terminal host.

## Métodos Terminal

| Método | Comportamento |
| --- | --- |
| `stdout(), stderr()` (estáticos) | Seleciona stream de saída. |
| `isTTY(), supportsColor()` | Detecção real de TTY e política de cores (respeita NO_COLOR, TERM=dumb e CLICOLOR=0). |
| `width(), height()` | Dimensões do console, 0 se redirecionado ou indisponível. |
| `write(text), writeLine(text)` | Texto seguro sem/com nova linha; escapa caracteres de controle exceto tab e newline. |
| `styled(text,fg,bg,flags)` | Fundo/frente ANSI 256 cores; -1 padrão, 0–255 paleta. |
| `rgb(text,r,g,b,flags)` | Cor RGB de frente, canais 0–255. |
| `clear(), clearLine(), reset()` | Limpa tela/linha ou atributos ANSI. |
| `cursorTo(row,column)` | Posição absoluta de 1 a 65535. |
| `cursorMove(dx,dy)` | Movimentação relativa, positivo direita/baixo; ±65535. |
| `hideCursor(), showCursor()` | Visibilidade do cursor. Restaure explicitamente. |
| `saveCursor(), restoreCursor()` | Salva/restaura posição onde ANSI for suportado. |
| `flush()` | Descarrega stream selecionado. |

Flags: 1 negrito, 2 atenuado, 4 itálico, 8 sublinhado, 16 reverso, 32 riscado; combine por soma. Escritas estilizadas restauram atributos ao final. RGB é aproximado à cor disponível em consoles Windows legados. Operações de cursor/limpeza são no-op em pipes, terminal dumb e consoles sem suporte a cursor ANSI. Pipes nunca recebem sequências de escape; styled/rgb preservam texto seguro. Limite de 64 KiB por escrita. Escrita/controles retornam 0 em sucesso/no-op, -1 inválido, -5 I/O host e -9 limite.

Essa biblioteca oferece controles de saída, não entrada interativa raw-mode, mouse ou desenho de tela. No AOT hospedado, o terminal pertence ao console host do broker (mesmo que o guest PE/ELF use pipes). Não se alega ganho de desempenho universal.
