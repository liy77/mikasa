# Terminal nativo (@terminal)

[English](../en/native-terminal.md)

Acesse stdout e stderr reais por uma API de classe. Detecta TTY, dimensões do terminal, 256 cores / RGB, estilos, cursores e limpeza. Usa o console nativo do sistema. No Windows o adaptador habilita ANSI quando disponível e adapta as cores em consoles legados.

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

Execute com `mikasa run --services main.mika`, VM explícita ou backend Rust; o JIT opcional usa a mesma ABI de host. O AOT independente não inclui os serviços de terminal host.

## Métodos Terminal

| Método | Comportamento |
| --- | --- |
| `stdout(), stderr()` (estáticos) | Seleciona stream de saída. |
| `is_tty(), supports_color()` | Detecção real de TTY e política de cores (respeita NO_COLOR, TERM=dumb e CLICOLOR=0). |
| `width(), height()` | Dimensões do console, 0 se redirecionado ou indisponível. |
| `write(text), write_line(text)` | Texto seguro sem/com nova linha; escapa caracteres de controle exceto tab e newline. |
| `styled(text,fg,bg,flags)` | Frente/fundo: -1 padrão, 0–255 paleta ANSI ou `0x1000000 + RRGGBB` para RGB. |
| `rgb(text,r,g,b,flags)` | Cor RGB de frente, canais 0–255. |
| `clear(), clear_line(), reset()` | Limpa tela/linha ou atributos ANSI. |
| `cursor_to(row,column)` | Posição absoluta de 1 a 65535. |
| `cursor_move(dx,dy)` | Movimentação relativa, positivo direita/baixo; ±65535. |
| `hide_cursor(), show_cursor()` | Visibilidade do cursor. Restaure explicitamente. |
| `save_cursor(), restore_cursor()` | Salva/restaura posição onde ANSI for suportado. |
| `alternate_screen(), main_screen()` | Apps de tela cheia: entra na tela alternativa (sem rolagem) e volta. |
| `begin_frame(), end_frame()` | Segura a saída e envia numa escrita só; um quadro que limpa a tela reenvia só as linhas que mudaram, e um igual não envia nada. |
| `enable_mouse(), disable_mouse()` | Mouse no `read_key`: `0x2000000 + tipo*1000000 + linha*1000 + coluna` (a partir de 1); tipo 1 movimento, 2 esquerdo, 3 direito, 4 roda acima, 5 roda abaixo, 6 soltar o botão esquerdo. |
| `flush()` | Descarrega stream selecionado. |

Flags: 1 negrito, 2 atenuado, 4 itálico, 8 sublinhado, 16 reverso, 32 riscado; combine por soma. Escritas estilizadas restauram atributos ao final. RGB é aproximado à cor disponível em consoles Windows legados. Operações de cursor/limpeza são no-op em pipes, terminal dumb e consoles sem suporte a cursor ANSI. Pipes nunca recebem sequências de escape; styled/rgb preservam texto seguro. Limite de 64 KiB por escrita. Escrita/controles retornam 0 em sucesso/no-op, -1 inválido, -5 I/O host e -9 limite.

## Cores, composição e TUI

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

`Color.rgb(r,g,b)` aceita canais de 0 a 255; `Color.palette(index)`
aceita a paleta ANSI 0–255, e `Color.default_color()` seleciona a cor padrão.
Cores predefinidas: `black()`, `red()`, `green()`, `yellow()`, `blue()`,
`magenta()`, `cyan()`, `white()`, `gray()`, `orange()`, `pink()`, `purple()`.
`valid()`, `code()`, `red_value()`, `green_value()`, `blue_value()` consultam
a cor; os canais retornam -1 para cores de paleta/padrão, sem simular RGB.
`Style.plain()`, `success()`, `warning()` e `error()` são presets.
`fg(color)`, `bg(color)`, `bold()`, `dim()`, `italic()`, `underline()`,
`reverse()` e `strike()` retornam um novo estilo; use um novo nome para o resultado. `Style::of(fg,bg,flags)` e `Style::text(color)` simplificam a criação.
`paint` combina RGB em primeiro plano e fundo, paleta ANSI e estilos.

`box_text(text,width)` cria uma moldura Unicode; `table(rows,width)` usa
linhas separadas por nova linha e colunas por tabulação (primeira linha é
cabeçalho). Células longas são truncadas para não ultrapassar a largura,
considerando caracteres largos. `progress(current,total,width)` desenha a
barra com porcentagem inteira. Esses widgets ficam legíveis mesmo em pipes.

## Seletor RGB interativo e menus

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

O menu seleciona índices a partir de zero com ↑/↓, Enter ou Esc (até 20
linhas). No seletor RGB, ↑/↓ ou Tab troca o canal R/G/B, ←/→ ajusta o
valor e Enter devolve uma Color RGB real. Esc ou Ctrl+C cancela.
Eventos retornam o código Unicode do caractere ou as teclas de `Key`:
`up()`, `down()`, `left()`, `right()`, `enter()`, `escape()`,
`backspace()`, `tab()`. Timeout de 1 a 300000 ms; -6 cancelado, -7
terminal indisponível, -8 tempo esgotado, -5 erro de I/O, -1 argumento
inválido. `pick_color` retorna Color inválida no erro (consulte `code()`;
-2 argumento inválido). As operações interativas exigem TTY de entrada e
saída; menu/seletor exigem cursor ANSI. Abrem tela alternativa temporária e
restauram tela, cursor e modo de entrada ao retornar ou durante unwind.
Não incluem mouse, janela GUI nem garantia após encerramento forçado.
Com NO_COLOR, o seletor mostra números RGB/hex sem prévia colorida.
No AOT hospedado, o terminal pertence ao console host do broker, mesmo
que o guest PE/ELF use pipes.

## Dashboard TUI completo (exemplo executável)

Um painel de release com cabeçalho RGB, estado, tabela, barra de progresso, aviso em moldura e teclado. Os valores são **demonstrativos**; o exemplo não executa builds nem processos. Ele usa somente as classes de `@terminal` e mantém texto seguro quando a saída é redirecionada.

![Dashboard de release Mikasa, com barra de progresso de 75%, tabela de quatro etapas, moldura de próxima ação e confirmação da tecla Enter](https://liy77.github.io/mikasa/assets/terminal-dashboard.png)

**Captura real:** saída ANSI de 76 × 24 células de uma PTY Linux isolada, gerada pelo backend Rust do Mikasa e reproduzida fielmente em PNG. A tecla Enter foi injetada na PTY; o programa confirmou o encerramento e restaurou o modo original do terminal. O fundo padrão do terminal pode variar conforme o tema. Toque ou clique na imagem para abrir a captura em tamanho original.

Execute [terminal_dashboard.mika](../../examples/native/terminal_dashboard.mika):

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

Validado: `mikasa check`, VM, VM com ownership e PE AOT hospedado produziram saída idêntica com streams redirecionados. O Rust gerado compilou e executou em uma PTY Linux real, com RGB, tabela, progresso de 75% e Enter. A captura não representa medição de desempenho; os tempos na tabela são dados de exemplo. Para reproduzir a imagem após compilar o backend Rust, use `scripts/capture-terminal-dashboard.py` em Linux/WSL, informando o executável gerado e um Chromium instalado. O script salva os bytes ANSI exatos, o HTML reconstruído e o PNG opcional, sem alterar o terminal do usuário.

### Composição de estilos

`Style.valid()` verifica cores e flags; `style.has(bit)` consulta uma
flag de 1, 2, 4, 8, 16 ou 32; `style.without(bit)` remove a flag numa nova
cópia, sem modificar o estilo original. `Terminal.paint_line(text,style)`
imprime texto estilizado seguido de uma quebra de linha.
`Terminal.rule(width,style)` imprime uma linha ASCII de hífens de 1 a 240
colunas. Estilos inválidos falham explicitamente; pipes não recebem ANSI.

`read_key` entrega Ctrl+A..Ctrl+Z como 1..26 (Ctrl+C é -6).
`Key` também nomeia home, end, page_up, page_down e delete.
Com o mouse ligado, `read_key` também entrega F1..F24 como 0x110010+n e combinações: a tecla especial mais 0x200000 (Shift), 0x400000 (Alt), 0x800000 (Ctrl); Ctrl+Espaço é 0x800020, Ctrl+/ é 0x80002F Ctrl+Shift+letra é 0x200000+1..26 e Alt+letra é 0x400000 mais a letra minúscula.

## Reaproveitar linhas desenhadas

Dentro de um quadro, `term.reuse(key)` repete o que foi desenhado antes com essa chave e devolve `1`; senão devolve `0`, e `term.keep()` guarda o que for desenhado em seguida. A chave deve conter tudo o que muda os bytes, inclusive a posição.

`term.reuse_at(key, row)` faz o mesmo para um desenho que pode mudar de lugar: deixe a linha fora da chave e passe a linha onde ele começa agora.
