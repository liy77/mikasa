# UI programática com Mocida (@uikit)

[English](../en/native-uikit.md)

Crie uma janela diretamente em um arquivo Mikasa comum. Importe a classe Window de @uikit, sem escrever .mui nem uma view declarativa. O mesmo construtor limitado atende os serviços Astra e a biblioteca Rust gerada. O processo mui-dev instalado renderiza controles reais pelo Mocida nativo. Internamente uma view .mika temporária e privada é entregue ao renderer, sem shell, controles simulados ou navegador.

## Primeira janela

```mikasa
import { Window } from @uikit
func main() {
    app = Window::new("Mikasa UIKit",580,440)
    println(app.valid())
    app.text("Welcome",30,16777215)
    app.button("Continue",160,42)
    app.counter("Count",3)
    app.toggle("Enabled",true)
    app.slider(0,100,65)
    app.input("Your name",220,42)
    if app.show() == 0 {
        app.wait(60000)
    }
    app.close()
}
```

Instale o renderer nativo do Mocida e defina MUI_DEV_BIN com o caminho do executável mui-dev compilado (e suas DLLs/bibliotecas compartilhadas). Também procura um mui-dev ao lado do executável, um workspace pré-compilado indicado por MOCIDA_RS_DIR ou o executável no PATH. Não instala dependências em tempo de execução.

```sh
mikasa run --services main.mika
mikasa run --backend vm main.mika
mikasa run --backend rust main.mika
```

O JIT opcional usa mikasa run --backend jit main.mika. Nos comandos antigos Astra, astra native-services main.mika, astra run main.mika e astra jit main.mika selecionam os modos equivalentes. O AOT executa código de máquina PE/ELF real com o host de serviços UIKit, não é independente do host. Os alvos AOT hospedados são Windows e Linux x86-64; a disponibilidade do renderer depende do sistema. Não se presume paridade de GPU/renderização entre plataformas.

## Métodos públicos de Window

| Método | Descrição |
| --- | --- |
| `Window::new(title,width,height)` | Cria uma janela independente; dimensões de 1 a 8192 pixels. |
| `valid(), status()` | Validade e estado; 0 construção, 1 host em execução, 2 host encerrou com sucesso, negativo erro. |
| `background(rgb)` | Cor de fundo RGB inteira, de 0 a 16777215. |
| `text(text,size,rgb)` | Texto com fonte de 1–128 e RGB. |
| `button(text,width,height)` | Botão real do Mocida; use buttonEvent para receber cliques. |
| `input(placeholder,width,height)` | Campo editável em uma linha. |
| `textArea(text,width,height)` | Campo de várias linhas. |
| `rectangle(width,height,rgb)` | Retângulo colorido com bordas arredondadas. |
| `image(path,width,height)` | Imagem local; resolve arquivo existente para caminho absoluto. |
| `counter(label,initial)` | Contador reativo local, botões de mais e menos. |
| `toggle(label,checked)` | Switch real com interação local. |
| `slider(min,max,value)` | Slider nativo com valor inicial. |
| `spacer(length)` | Espaçador transparente de 0–256 px. |
| `divider(rgb)` | Separador fixo de 240 pixels. |
| `beginStack(horizontal,gap,padding)` | Abre stack aninhada horizontal ou vertical; espaçamento e padding de 0–256. |
| `endStack()` | Fecha a stack atual. |
| `show()` | Inicia o processo do renderer; sucesso no spawn não prova um frame renderizado. |
| `wait(ms)` | Espera a saída do host até 120000 ms. Retorna o código de saída do renderer ou -12 no timeout. |
| `capture(path,ms)` | Renderiza em janela oculta separada e salva PNG completo, sem sobrescrever arquivos. Antes de show(). |
| `close()` | Libera handle, encerra o processo correspondente se necessário e remove fonte temporária. |

As operações retornam 0 em sucesso e negativos nos erros: -1 I/O/renderer, -2 handle inválido, -3 entrada inválida, -7 estado incorreto (inclui stack não fechada ou host já em execução), -11 capacidade, -12 timeout. Limites: 16 janelas simultâneas, 256 entradas de widgets/stacks por janela, aninhamento 16 e 4096 bytes de texto por campo. Chame close explicitamente em cada janela. No Rust, o registro de handles pertence à thread criadora; não compartilhe entre threads. Execute apenas aplicações confiáveis, pois o renderer pode acessar o sistema de arquivos do host.

## Captura reproduzível

O exemplo [uikit_window.mika](../../examples/native/uikit_window.mika) gera um PNG de 580 × 440 com texto, botão, retângulo, contador, switch, slider e campo de entrada reais. Execute em pasta sem uikit-preview.png e com o renderer configurado. [Veja a captura Windows Direct3D12](https://liy77.github.io/mikasa/assets/uikit-preview.png).

```sh
mikasa run --services examples/native/uikit_window.mika
```

Validação de 24/12/2026, Windows x86-64 com Direct3D12: a VM, o AOT PE hospedado e o Rust gerado executaram o mesmo exemplo com 15 verificações verdadeiras; os três PNGs foram idênticos byte a byte (14.207 bytes; SHA-256 `8033417c721eda04752436c8d84ec048acf28c7eee51c71c57801bffc4ea4c70`). Não é um teste de desempenho nem de outros renderers.

Esse caminho inclui inicialização do renderer, GPU, oito frames, codificação PNG e encerramento do host; não mede apenas criação de widgets. Nenhum ganho sobre Rust ou Blood é alegado sem medição comparável.

A API ampliada abaixo expõe controles comuns. Animações/cenas arbitrárias, reconfiguração após show(), callbacks em closures Mikasa e leitura de texto continuam fora do escopo. Para esses casos use a API existente de host/renderer MocidaUI. O contador, switch e slider interagem dentro da árvore real de widgets; não simulam callbacks no Mikasa.

## Controles nativos ampliados e componentes reutilizáveis

`widget(tipo, texto, propriedadesJson)` e `beginContainer(tipo, propriedadesJson)` / `endContainer()` permitem usar diretamente os controles do Mocida. O texto é a legenda dos controles de texto, botão, checkbox, radio, switch, textarea e itens de abas, ou caminho local da imagem. Use texto vazio quando o controle utiliza propriedades nomeadas. JSON é **dados**, não código: propriedades e componentes desconhecidos, IDs duplicados, valores inválidos e `onClick` arbitrário são rejeitados. Cores são RGB inteiro ou `"#rrggbb"` / `"#rrggbbaa"`, dimensões são pixels. Crie componentes reutilizáveis em funções/classes normais do Mikasa, sem escrever `.mui`.

```mikasa
import { Window } from @uikit
func main() {
    app = Window::new("Preferences", 480, 380)
    app.beginGrid(2, 10, 40)
    app.checkbox("Notifications", true)
    app.widget("RadioButton", "Local", "{\"group\":\"scope\",\"selected\":true}")
    app.endContainer()
    app.progress(64, 100, 400, 12)
    app.buttonEvent("Save", 400, 44, 42)
    if app.show() == 0 {
        event = app.pollEvent(30000)
        if event == 42 { println("Saved") }
    }
    app.close()
}
```

| Componente | Propriedades selecionadas |
| --- | --- |
| `Text`, `Button` | `size`, `fontSize`, `fontFamily`, `weight`, `textAlign`, `color` (texto), `background`, `hoverBackground`, `textColor`, `radius`, `enabled` (botão) |
| `Input`, `TextArea` | `value`, `placeholder`, `size`, `fontFamily`, `background`, `textColor`, `placeholderColor`, `caretColor`, `selectionColor`, `borderColor`, `borderColorFocused`, `radius`, `padding`, `maxLength`, `password`, `autofocus` |
| `Checkbox`, `RadioButton`, `Switch` | `value` ou `selected`, `group` (radio), `size`, `labelSize`, `textColor`, cores próprias de marcação e fundo |
| `Slider`, `ProgressBar`, `Spinner` | `value`, `min`, `max`, `trackColor`, `fillColor`, `knobColor`, `trackHeight`, `knobRadius`, `indeterminate`, `radius`, `color`, `thickness`, `speed` conforme componente |
| `Image`, `Icon` | Caminho local da imagem, `fillMode`, `radius`; ícone `glyph`, `fontFamily`, `size`, `tint`, `fallback` local |
| `Stack`, `HStack`, `VStack` | `orientation`, `gap`, `padding`, `align`, `justify`, `wrap`, `rowGap`, `columnGap` e padding por lado |
| `Grid`, `GridView`, `ListView` | `columns`, `cellWidth`, `cellHeight`, `gap`, `itemHeight` conforme componente |
| `Scroll` | `direction`, `gap`, `wheelSpeed`, `dragScroll`, `scrollbar`, cores e largura da barra |
| `Rectangle`, `Glass`, `Popup` | `background`, `radius`, `borderColor`, `borderWidth`, `padding`, `gap`, `zIndex`, `visible` |
| `Dialog` | `cardWidth`, `cardHeight`, `cardColor`, `backdropColor`, `radius`, `dismissOnBackdrop`, `visible` |
| `TabBar`, `SegmentedControl`, `NavBar` | `selected`, cores e tamanho; somente filhos `TabItem`, `Segment`, `NavItem` respectivamente (`symbol`, `icon` local, `value`) |

Propriedades comuns `id`, `width`, `height`, `x`, `y`, `opacity` também são aceitas. O resultado depende da versão do renderer Mocida instalada. A API não promete todas as expressões MUI, componentes especializados de mídia ou 3D.

Métodos simplificados: `checkbox(label, checked)`, `progress(value, max, width, height)`, `spinner(radius, color)`, `beginGrid(columns, gap, cellHeight)`, `beginScroll(width, height, gap)`, `beginList(width, height, itemHeight)`, `beginTabs(width, height, selected, eventId)`, `tab(label)`, `buttonEvent(label, width, height, eventId)`, `sliderEvent(min, max, value, eventId)`. Feche cada container com `endContainer()`.

### Eventos do host real

Um `eventId` positivo e único habilita clique do botão ou mudança de slider inteiro/aba/segmento. `pollEvent(timeoutMs)` retorna o ID (0 sem evento); `eventValue()` retorna o último valor (1 no clique, inteiro atual do slider, índice de seleção começando em zero). Alterações são consolidadas por um timer de sinal real do MUI a cada 50 ms. Cada janela tem uma fila independente de 256 eventos; `droppedEvents()` retorna perdas por lotação. Não há callbacks de Mikasa atravessando o processo do renderer. Inputs funcionam localmente, mas leitura arbitrária de texto, mudanças externas ao vivo e closures de callback arbitrárias não foram implementadas. Falhas de renderização continuam sendo expostas por `status()`/`wait()` e `capture()`.

[Exemplo do dashboard](../../examples/native/uikit_dashboard.mika) · [Exemplo interativo de eventos](../../examples/native/uikit_events.mika).

[Abra a captura real do dashboard ampliado](https://liy77.github.io/mikasa/assets/uikit-dashboard.png) (640 × 620, Windows Direct3D12).

Validação da expansão (25/12/2026, Windows x86-64): 22 verificações de builder em VM, owned VM e AOT PE; 24 verificações do dashboard e PNG idêntico em VM, owned VM, PE, ELF via WSL com broker Windows e Rust gerado. O teste de eventos `scripts/test-uikit-events.ps1` usa a automação nativa do Mocida sem mover o mouse do sistema: botão 42/1, slider 43/82, aba 44/1 em VM, owned e PE. O JIT não foi executado nesta rodada.
