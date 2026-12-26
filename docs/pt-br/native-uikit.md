# @uikit — referência completa

[English](../en/native-uikit.md)

Crie interfaces desktop em Mikasa **Native AOT**, com componentes tipados, eventos e sinais reais do Mocida. O código do aplicativo vira código de máquina nativo; o renderer continua um processo especializado. Não é necessário usar Precise. A biblioteca não instala automaticamente o renderer.

[Primeira janela](#primeira-janela) · [Ciclo de vida](#ciclo-de-vida-da-janela) · [Controles](#controles-e-feedback) · [Layout](#layout-e-composição) · [Anchors](#anchors-e-posicionamento) · [Eventos](#eventos-e-polling) · [Propriedades](#propriedades-json) · [Erros](#limites-e-erros) · [Vidro desktop](#vidro-líquido-sobre-a-área-de-trabalho-windows) · [Host avançado](#integração-avançada-mocida-no-mesmo-processo) · [Capturas](#captura-reproduzível)

| Perfil | Importação | Execução |
| --- | --- | --- |
| Native AOT (principal) | `Window`, `SignalBridge`, `DesktopGlass` | Código nativo hospedado; renderer externo compatível. VM, JIT e Rust gerado usam a mesma API. |
| Host avançado no mesmo processo | APIs emprestadas de `mui-runtime` | Integração opcional Precise; não exigida pelo SignalBridge normal. |

## Primeira janela

```mikasa
import { Window, Text, Button, Counter, Toggle, Slider, Input, Color } from @uikit
func main() {
    app = Window::new("Mikasa UIKit",580,440)
    println(app.valid())
    app.widget(Text::new("Welcome",30,Color::white()))
    app.widget(Button::new("Continue",160,42))
    app.widget(Counter::new("Count",3))
    app.widget(Toggle::new("Enabled",true))
    app.widget(Slider::new(0,100,65))
    app.widget(Input::new("Your name",220,42))
    if app.show() == 0 {
        app.wait(60000)
    }
    app.close()
}
```

Instale o renderer nativo do Mocida e defina MUI_DEV_BIN com o caminho do executável mui-dev compilado (e suas DLLs/bibliotecas compartilhadas). Também procura um mui-dev ao lado do executável, um workspace pré-compilado indicado por MOCIDA_RS_DIR ou o executável no PATH. Não instala dependências em tempo de execução.

```sh
mikasa run --services main.mika
```

O caminho principal é o Native AOT com serviços. Os modos complementares podem ser selecionados com `--backend vm`, `--backend jit` (feature opcional) ou `--backend rust`. O AOT executa código de máquina PE/ELF real com o host de serviços UIKit, não é independente do host. Os alvos AOT hospedados são Windows e Linux x86-64; a disponibilidade do renderer depende do sistema. Não se presume paridade de GPU/renderização entre plataformas.

## Ciclo de vida da janela

| Assinatura | Descrição |
| --- | --- |
| `Window::new(title: &str, width: int, height: int) -> Window` | Cria um construtor independente; dimensões 1–8192 px, título não vazio. |
| `Window::open_mui(path: &str) -> Window` | Prepara um arquivo MUI local existente (caminho até 4096 bytes); `show()` inicia o renderer de sinais compatível. |
| `valid() -> bool` | Verdadeiro se status não for negativo. Não significa que uma janela renderizou. |
| `status() -> int` | 0 em construção, 1 em execução, 2 encerrado com sucesso, erro negativo. |
| `background(color: int) -> int` | Define o fundo RGB da janela antes de abrir. |
| `show() -> int` | Inicia o renderer; exige uma árvore não vazia com contêineres fechados ou um arquivo MUI existente. |
| `wait(timeout: int) -> int` | Espera o encerramento (0–120000 ms); retorna código do renderer ou erro negativo. |
| `capture(path: &str, timeout: int) -> int` | Antes de show, salva PNG completo em arquivo novo; timeout 100–120000 ms. |
| `close() -> int` | Libera handle, encerra/coleta renderer e remove arquivos temporários próprios. |

## Controles e feedback

| Assinatura | Descrição |
| --- | --- |
| `text(text: &str, size: int, color: int) -> int` | Texto; tamanho 1–128 e RGB. |
| `button(text: &str, width: int, height: int) -> int` | Botão sem evento entregue ao Mikasa. |
| `input(text: &str, width: int, height: int) -> int` | Entrada de linha única com placeholder. |
| `textArea(text: &str, width: int, height: int) -> int` | Área de texto editável multilinha. |
| `rectangle(width: int, height: int, color: int) -> int` | Retângulo arredondado colorido. |
| `image(path: &str, width: int, height: int) -> int` | Resolve uma imagem local existente. |
| `counter(text: &str, initial: int) -> int` | Contador reativo local: inicial -1000000–1000000. |
| `toggle(text: &str, checked: bool) -> int` | Interruptor local. |
| `slider(min: int, max: int, value: int) -> int` | Slider local, min < max e min <= value <= max. |
| `signalInt(signal: int, initial: int) -> int` | Declara um sinal inteiro e texto ao vivo; renderer nativo dedicado. |
| `signalBool(signal: int, initial: bool) -> int` | Declara sinal 0/1 e texto atualizado; renderer compatível. |
| `signalString(signal: int, initial: &str) -> int` | Declara sinal UTF-8, limitado a 4096 bytes; requer protocolo de string no renderer. |
| `signalSlider(signal: int, min: int, max: int, value: int) -> int` | Declara slider e texto ligados ao mesmo sinal inteiro nativo. |
| `checkbox(label: &str, checked: bool) -> int` | Caixa de seleção com valor booleano inicial. |
| `progress(value: int, max: int, width: int, height: int) -> int` | Indicador de progresso; max > 0, value em 0..max. |
| `spinner(radius: int, color: int) -> int` | Spinner indeterminado, raio 0–256 e RGB. |
| `spacer(length: int) -> int` | Espaçador transparente, 0–256 px. |
| `divider(color: int) -> int` | Divisor fixo de 240 pixels, RGB. |

## Componentes tipados

Importe cada controle e passe seu construtor diretamente a `widget(component: Widget)`, sem nome textual do tipo de controle nem string JSON.

```mikasa
import { Window, Text, Rectangle, ButtonEvent, Color } from @uikit
func main() {
    app = Window::new("Typed widgets", 480, 360)
    app.widget(Text::new("Hello!", 24, Color::white()))
    app.widget(Rectangle::new(180, 80, Color::blue()))
    app.widget(ButtonEvent::new("Save", 140, 40, 7))
    app.show()
    app.wait(30000)
    app.close()
}
```

`Widget` é um descritor gerenciado de uso único: `widget()` o consome mesmo se o renderer rejeitar os argumentos. Chame `close()` se descartar o descritor sem inseri-lo. A API antiga de três argumentos passou a se chamar `widgetJson(kind, label, propertiesJson)`; atualize suas chamadas. Layouts e estilos avançados, contêineres personalizados e controles exclusivamente nativos continuam com a API explícita de propriedades. Métodos diretos como `app.text()` não mudaram.

| Construtor | Equivalente |
| --- | --- |
| `Text::new(label: &str, size: int, color: int)` | `app.text(...)` |
| `Button::new(label: &str, width: int, height: int)` | `app.button(...)` |
| `Input::new(label: &str, width: int, height: int)` | `app.input(...)` |
| `Rectangle::new(width: int, height: int, color: int)` | `app.rectangle(...)` |
| `TextArea::new(label: &str, width: int, height: int)` | `app.textArea(...)` |
| `Image::new(path: &str, width: int, height: int)` | `app.image(...)` |
| `Counter::new(label: &str, initial: int)` | `app.counter(...)` |
| `Toggle::new(label: &str, checked: bool)` | `app.toggle(...)` |
| `Slider::new(minimum: int, maximum: int, value: int)` | `app.slider(...)` |
| `Spacer::new(length: int)` | `app.spacer(...)` |
| `Divider::new(color: int)` | `app.divider(...)` |
| `RadioButton::new(label: &str, group: int, selected: bool)` | Seleção em grupo nativo, grupo 1–256. |
| `Checkbox::new(label: &str, checked: bool)` | `app.checkbox(...)` |
| `ProgressBar::new(value: int, maximum: int, width: int, height: int)` | `app.progress(...)` |
| `Spinner::new(radius: int, color: int)` | `app.spinner(...)` |
| `ButtonEvent::new(label: &str, width: int, height: int, eventId: int)` | `app.buttonEvent(...)` |
| `SliderEvent::new(minimum: int, maximum: int, value: int, eventId: int)` | `app.sliderEvent(...)` |
| `FlexSpacer::new(length: int)` | `app.flexSpacer(...)` |
| `StretchDivider::new(color: int)` | `app.stretchDivider(...)` |

## Layouts e cores tipados

Stacks e camadas simples não precisam de JSON. `HStack::new(spacing, padding, alignment)`, `VStack::new(spacing, padding, alignment)` e `ZStack::new(height, alignment, padding)` retornam um `Layout` reutilizável. Defina a raiz com `app.layout(layout)` antes dos widgets; aninhe com `app.begin(layout)` e feche com `app.end()`. O playground mantém a raiz vertical stretch.

```mikasa
import { Window, Text, Rectangle, ZStack, Align, Color } from @uikit
func main() {
    app = Window::new("Layers", 480, 340)
    app.widget(Text::new("ZStack", 28, Color::white()))
    app.begin(ZStack::new(180, Align::bottomTrailing(), 12))
    app.widget(Rectangle::rounded(160, 80, Color::rgb(37,99,235), 16))
    app.widget(Text::centered("Layer", 18, Color::white(), 112, 38))
    app.end()
    app.show()
    app.wait(30000)
    app.close()
}
```

- `Color::rgb(vermelho, verde, azul)` aceita canais de 0 a 255; canais inválidos produzem -1, rejeitado ao aplicar ao widget. Auxiliares: `white()`, `black()`, `gray()`, `red()`, `green()`, `blue()`, `cyan()`, `orange()`, `purple()`, `yellow()`, `pink()`.
- `Align::start()`, `center()`, `end()`, `stretch()` para HStack/VStack. ZStack aceita `center()`, `topLeading()`, `top()`, `topTrailing()`, `leading()`, `trailing()`, `bottomLeading()`, `bottom()`, `bottomTrailing()`.
- `Text::centered(label, size, color, width, height)` e `Rectangle::rounded(width, height, color, radius)` oferecem dimensões explícitas para camadas. Use `Text::anchored` e `Rectangle::anchored`/`anchoredRounded` para anchors individuais nativos. Propriedades avançadas fora desses construtores continuam em `widgetJson`.

Os campos de Widget continuam acessíveis em baixo nível no Mikasa atual; crie descritores apenas pelos construtores indicados. O uso único é uma convenção de API aplicada aos descritores genuínos alocados, não uma fronteira de isolamento contra falsificação.

## Layout e composição

| Assinatura | Descrição |
| --- | --- |
| `begin(layout: Layout) -> int` | Abre um layout tipado. |
| `layout(layout: Layout) -> int` | Configura a raiz tipada antes dos controles. |
| `end() -> int` | Fecha o layout atual. |
| `beginStack(horizontal: bool, gap: int, padding: int) -> int` | Horizontal se true, senão vertical; gap/padding 0–256. |
| `rootLayout(kind: &str, propertiesJson: &str) -> int` | Configura a raiz antes de adicionar controles; Stack, HStack, VStack, ZStack. |
| `beginHStack(propertiesJson: &str) -> int` | Abre HStack real; use alignment/spacing/padding. |
| `beginVStack(propertiesJson: &str) -> int` | Abre VStack real. |
| `beginZStack(propertiesJson: &str) -> int` | Abre camadas sobrepostas, com alinhamento e anchors. |
| `beginStackAligned(horizontal: bool, spacing: int, padding: int, alignment: &str) -> int` | HStack ou VStack com alignment validado. |
| `flexSpacer(minLength: int) -> int` | Spacer flexível que preenche espaço livre no eixo do stack. |
| `stretchDivider(thickness: int, color: int) -> int` | Divider que ocupa o eixo transversal do stack. |
| `endStack() -> int` | Fecha o contêiner atual. |
| `beginGrid(columns: int, gap: int, cellHeight: int) -> int` | Grade; colunas 1–64. |
| `beginScroll(width: int, height: int, gap: int) -> int` | Contêiner com rolagem. |
| `beginList(width: int, height: int, itemHeight: int) -> int` | Contêiner ListView. |
| `beginTabs(width: int, height: int, selected: int, eventId: int) -> int` | TabBar, índice inicial 0–63; ID de evento obrigatório. |
| `tab(label: &str) -> int` | Adiciona TabItem à TabBar. |
| `widgetJson(kind: &str, label: &str, propertiesJson: &str) -> int` | Controle folha validado (veja tabelas de propriedades). |
| `beginContainer(kind: &str, propertiesJson: &str) -> int` | Contêiner validado (veja tabelas de propriedades). |
| `endContainer() -> int` | Fecha o contêiner atual (igual a endStack). |

## Anchors e posicionamento

Os stacks do Mocida têm três conceitos independentes. `alignment` em HStack/VStack alinha filhos no eixo transversal; `align` também pode sobrescrever a posição do próprio filho; `justify` distribui filhos no eixo principal. `anchor` posiciona relativamente às bordas do pai, particularmente em ZStack/camadas ou em layout livre. Anchors são calculados pelo renderer; não são coordenadas copiadas ou um sistema de restrições entre widgets.

- HStack é linha, VStack é coluna, ZStack sobrepõe camadas.
- `rootLayout` deve anteceder qualquer entrada. Sem ele, permanece o Stack vertical histórico.
- `anchor`: center, top, bottom, left, right, topLeft, topCenter, topRight, centerLeft, centerRight, bottomLeft, bottomCenter, bottomRight. Em um único eixo, o outro fica no início.
- ZStack `alignment` também aceita topLeading, topTrailing, bottomLeading, bottomTrailing, leading e trailing.
- `freeLayout: true` e `position: "absolute"`/fixed/sticky são opções do renderer Mocida completo. Use anchors em overlays ou posições explícitas; um stack normal organiza os itens por fluxo.
- `flexSpacer(minLength)` e `stretchDivider(thickness, color)` geram os componentes reais Spacer e Divider, sem mudar as funções fixas spacer/divider anteriores.
- `width: "Window.width"` e `height: "Window.height"` são os dois tokens de expressão permitidos para dimensionamento da janela. Não são strings arbitrárias de código. Nenhuma expressão customizada é executada pelo construtor.
- `margin` e padding em stacks suportam números e listas de 1–4 números (como CSS); marginX/Y, paddingX/Y e per-edge sobrescrevem o valor geral, conforme a API Mocida.
- `minWidth`, `maxWidth`, `minHeight`, `maxHeight`, `aspectRatio`, `flexGrow`, `flexShrink`, `colSpan`/rowSpan são propriedades reais de restrição/flex/grid. Não há referência direta a outro widget C por ponteiro.

Use `VStack::fill(spacing, padding, alignment)` ou `HStack::fill(...)` com `app.layout` para preencher a janela. `ZStack::sized(width, height, alignment, padding)` define dimensões explícitas. O construtor `Anchor::topLeft(margin)` (ou qualquer uma das 13 posições abaixo) aceita margem uniforme de 0 a 256. `Text::anchored(label,size,color,anchor)`, `Rectangle::anchored(width,height,color,anchor)` e `Rectangle::anchoredRounded(width,height,color,radius,anchor)` geram as propriedades nativas de ancoragem; o playground web simples não executa essas âncoras de folhas individuais.

```mikasa
import { Window, VStack, HStack, ZStack, Text, Rectangle, Button, FlexSpacer, StretchDivider, Align, Anchor, Color } from @uikit
func main() {
    app = Window::new("Anchors", 640, 480)
    app.layout(VStack::fill(12, 16, Align::stretch()))
    app.begin(HStack::new(8, 4, Align::center()))
    app.widget(Text::new("Mikasa", 24, Color::white()))
    app.widget(FlexSpacer::new(12))
    app.widget(Button::new("Save", 110, 40))
    app.end()
    app.widget(StretchDivider::new(1, Color::gray()))
    app.begin(ZStack::sized(600, 240, Align::center(), 0))
    app.widget(Text::anchored("Top left", 16, Color::white(), Anchor::topLeft(8)))
    app.widget(Rectangle::anchoredRounded(120, 60, Color::rgb(68,136,247), 12, Anchor::bottomRight(8)))
    app.end()
    if app.show() == 0 { app.wait(60000) }
    app.close()
}
```

A mesma API de construção funciona por serviços hospedados (VM/AOT e Rust gerado). O suporte de desenho depende da versão do renderer e do backend selecionado; o modo desktop estrito tem uma preflight menor e pode rejeitar hierarquias/props avançadas. Não declare equivalência GTK/Win32/AppKit apenas porque o builder devolveu 0. O teste tipado [uikit_layout_state.mika](../../examples/native/uikit_layout_state.mika) verifica construção/erros sem abrir janela.


## Eventos e polling

| Assinatura | Descrição |
| --- | --- |
| `buttonEvent(label: &str, width: int, height: int, eventId: int) -> int` | Botão que entrega ID e valor 1 ao clicar. |
| `sliderEvent(min: int, max: int, value: int, eventId: int) -> int` | Slider que entrega valor inteiro ao mudar. |
| `pollEvent(timeout: int) -> int` | Próximo ID; 0 sem evento; timeout 0–120000 ms. |
| `eventValue() -> int` | Valor do último evento recebido, inicializado em 0. |
| `droppedEvents() -> int` | Quantidade descartada por fila cheia após a abertura. |

### Eventos do host real

Um `eventId` positivo e único habilita clique do botão ou mudança de slider inteiro/aba/segmento. `pollEvent(timeoutMs)` retorna o ID (0 sem evento); `eventValue()` retorna o último valor (1 no clique, inteiro atual do slider, índice de seleção começando em zero). Alterações são consolidadas por um timer de sinal real do MUI a cada 50 ms. Cada janela tem uma fila independente de 256 eventos; `droppedEvents()` retorna perdas por lotação. Não há callbacks de Mikasa atravessando o processo do renderer. Inputs funcionam localmente, mas leitura arbitrária de texto, mudanças externas ao vivo e closures de callback arbitrárias não foram implementadas. Falhas de renderização continuam sendo expostas por `status()`/`wait()` e `capture()`.

### Preferências tipadas

```mikasa
import { Window, Checkbox, RadioButton, ProgressBar, ButtonEvent } from @uikit
func main() {
    app = Window::new("Preferences", 480, 380)
    app.beginGrid(2, 10, 40)
    app.widget(Checkbox::new("Notifications", true))
    app.widget(RadioButton::new("Local", 1, true))
    app.end()
    app.widget(ProgressBar::new(64, 100, 400, 12))
    app.widget(ButtonEvent::new("Save", 400, 44, 42))
    if app.show() == 0 {
        event = app.pollEvent(30000)
        if event == 42 { println("Saved") }
    }
    app.close()
}
```

## Propriedades JSON

Use `widget` para componentes folha e `beginContainer` para contêineres; sempre feche com `endContainer()`. JSON é dado validado, não código. Todas as propriedades abaixo são aceitas pelo construtor; suporte visual depende do renderer compatível.



Propriedades comuns a todos: `id`, `width`, `height`, `x`, `y`, `opacity`. Rectangle pode ser folha ou contêiner. TabBar, SegmentedControl e NavBar aceitam exclusivamente TabItem, Segment e NavItem respectivamente como filhos.

| Controle ou contêiner | Propriedades específicas |
| --- | --- |
| `Text` | `size`, `fontSize`, `color`, `fontFamily`, `weight`, `textAlign`, `align`, `hAlign`, `vAlign`, `wrap`, `padding`, `lineHeight`, `visibleChars`, `bold`, `italic`, `underline`, `strikethrough` |
| `Button` | `size`, `fontSize`, `background`, `hoverBackground`, `textColor`, `radius`, `borderWidth`, `fontFamily`, `weight`, `textAlign`, `bold`, `italic`, `underline`, `strikethrough`, `enabled`, `cursor`, `eventId` |
| `Input` | `value`, `placeholder`, `size`, `fontSize`, `fontFamily`, `background`, `textColor`, `placeholderColor`, `caretColor`, `selectionColor`, `borderColor`, `borderColorFocused`, `borderWidth`, `radius`, `padding`, `maxLength`, `password`, `autofocus` |
| `TextArea` | `value`, `placeholder`, `size`, `fontSize`, `fontFamily`, `background`, `textColor`, `selectionColor`, `borderColor`, `borderWidth`, `radius`, `padding`, `maxLength`, `lineSpacing`, `lineNumbers`, `cursor`, `highlight`, `wrap` |
| `Checkbox` | `value`, `size`, `background`, `checkColor`, `borderColor`, `borderWidth`, `radius`, `labelSize`, `textColor` |
| `RadioButton` | `selected`, `group`, `size`, `boxColor`, `dotColor`, `borderColor`, `borderWidth`, `labelSize`, `textColor`, `enabled` |
| `Switch` | `value`, `onColor`, `offColor`, `knobColor`, `borderColor`, `borderWidth`, `labelSize`, `textColor` |
| `Slider` | `min`, `max`, `value`, `trackColor`, `fillColor`, `knobColor`, `trackHeight`, `knobRadius`, `eventId` |
| `ProgressBar` | `value`, `max`, `trackColor`, `fillColor`, `radius`, `indeterminate` |
| `Spinner` | `radius`, `color`, `thickness`, `speed` |
| `Image` | `fillMode`, `radius` |
| `Icon` | `glyph`, `fontFamily`, `size`, `tint`, `fallback` |
| `Spacer` | `minLength` |
| `Divider` | `thickness`, `color`, `background` |
| `Link` | `href`, `size`, `fontSize`, `color`, `textColor`, `fontFamily`, `weight`, `bold`, `italic`, `underline`, `strikethrough` |
| `Video` | `fillMode`, `radius`, `repeat`, `muted`, `volume`, `autoplay` |
| `WebView` | `url`, `radius`, `borderColor`, `borderWidth` |
| `TabItem / Segment` | `symbol`, `icon` |
| `NavItem` | `value` |
| `Rectangle` | `background`, `fill`, `color`, `radius`, `radiusTL`, `radiusTR`, `radiusBL`, `radiusBR`, `borderColor`, `borderWidth`, `borderTopWidth`, `borderRightWidth`, `borderBottomWidth`, `borderLeftWidth`, `borderStyle`, `padding`, `gap`, `zIndex`, `visible` |
| `Stack / HStack / VStack / ZStack` | `orientation`, `gap`, `spacing`, `padding`, `align`, `alignment`, `justify`, `wrap`, `freeLayout`, `rowGap`, `columnGap`, `background`, `radius`, `borderColor`, `borderWidth`, `paddingX`, `paddingY`, `paddingLeft`, `paddingRight`, `paddingTop`, `paddingBottom` |
| `Grid` | `columns`, `gap`, `cellHeight`, `padding` |
| `Scroll` | `direction`, `gap`, `wheelSpeed`, `dragScroll`, `scrollbar`, `scrollbarColor`, `scrollbarTrackColor`, `scrollbarWidth` |
| `ListView` | `itemHeight` |
| `GridView` | `columns`, `cellWidth`, `cellHeight` |
| `Glass` | `background`, `radius`, `tint`, `tintOpacity`, `blur`, `refraction`, `noise`, `padding`, `gap`, `orientation`, `align`, `justify`, `visible` |
| `Dialog` | `cardWidth`, `cardHeight`, `cardColor`, `backdropColor`, `radius`, `dismissOnBackdrop`, `visible` |
| `Popup` | `background`, `radius`, `borderColor`, `borderWidth`, `padding`, `gap`, `zIndex`, `visible` |
| `TabBar / SegmentedControl` | `selected`, `background`, `selectedColor`, `selectedBackground`, `textColor`, `selectedTextColor`, `borderColor`, `borderWidth`, `radius`, `iconSize`, `fontSize`, `eventId` |
| `NavBar` | `brand`, `selected`, `background`, `titleColor`, `textColor`, `selectedTextColor`, `fontSize`, `brandSize`, `fontFamily`, `borderColor`, `borderWidth` |

### Propriedades compartilhadas adicionais

| Categoria | Propriedades |
| --- | --- |
| Layout | `anchor`, `align`, `margin`, `marginX/Y`, `marginTop/Right/Bottom/Left`, `minWidth/Height`, `maxWidth/Height`, `aspectRatio`, `flexGrow`, `flexShrink`, `grow`, `shrink`, `position`, `top`, `right`, `bottom`, `left`, `colSpan`, `rowSpan`, `gridColumnSpan`, `gridRowSpan` |
| Transformações | `scale`, `scaleX/Y`, `translateX/Y`, `transformOriginX/Y` |
| Composição visual e eventos locais | `overflow`, `overflowClip`, `clipRadius`, `blendMode`, `propagatingEvents`, `hoverOpacity`, `hoverScale`, `focusRingColor`, `focusRingWidth`, `backdropBlur`, `filterBlur`, `sheen`, `reflect`, `reflectHeight`, `reflectOpacity` |
| Animações do renderer | `transitionMs`, `transitionEase`, `animateIn` (fadeIn, popIn, slideUp), `fadeIn`, `fadeOut` |
| Gradientes | `gradientFrom`, `gradientTo`, `gradientMid`, `gradientDir` (vertical, horizontal, diagonal, diagonalAlt, radial, conic), `colors` (2–4 cores/2–4 colors) |

Text, Rectangle e Stack/HStack/VStack/ZStack possuem gradientes próprios de dois pontos: use gradientFrom/gradientTo. Nesses controles colors e gradientMid são rejeitados; Text aceita apenas gradiente vertical, horizontal e diagonais. Propriedades compartilhadas não se aplicam às declarações filhas TabItem, Segment e NavItem. Insets top/right/bottom/left exigem position.

Link usa label e href http(s) explícito, aberto pelo renderer ao clicar; Video exige arquivo local existente como label; WebView usa label vazio e url http(s) explícita. Estes controles requerem dependências do renderer (vídeo/webview), não oferecem funções de navegador ou retorno de texto no broker; carregue apenas conteúdo confiável e autorizado. A biblioteca não realiza navegação ou captura por importar @uikit.

### Valores e validação

- Cores: RGB inteiro (0–16777215) ou strings #rrggbb / #rrggbbaa.
- `id` único por janela, 1–128 bytes, ASCII alfanumérico, _ e -.
- Dimensões: 1–8192 (ou tokens Window definidos acima); coordenadas e zIndex -8192–8192; opacidade 0–1.
- Texto: Strings UTF-8 até 4096 bytes, sem NUL. Caminhos de imagem e propriedades icon/fallback exigem arquivos locais existentes.
- Para Input use label vazio e placeholder/value no JSON. TextArea usa label inicial se value não estiver presente.
- Valores de slider: -1000000–1000000, min < max; com evento, apenas inteiros. Seleção: inteiro 0–63; ProgressBar: 0 <= value <= max, max > 0.
- `orientation`: horizontal, vertical; `direction`: horizontal, vertical, both; `align`: start, center, end, stretch; `justify`: start, center, end, spaceBetween.
- `textAlign`: left, center, right; `weight`: normal, bold, light, medium, semibold; `cursor`: default, pointer, text.
- `fillMode`: none, stretch, scale, tile, center, fit, fitwidth, fitheight, cover. TextArea wrap: word, none, char; Text também aceita fit/ellipsis; Stack wrap é booleano.
- Cada JSON: objeto de até 16384 bytes e 32 propriedades, sem código onClick arbitrário.

## Limites e erros

Operações do construtor retornam 0 no sucesso. Trate erros antes de seguir. Cada janela aceita no máximo 256 entradas, profundidade 16 e fila de 256 eventos. Até 16 janelas simultâneas. Handles pertencem à thread de criação; feche explicitamente. O renderer possui acesso ao sistema do host: execute somente apps confiáveis.

| Código | Significado |
| --- | --- |
| -1 | Falha de I/O do host ou renderer |
| -2 | Handle inválido |
| -3 | Entrada inválida ou valor não aceito |
| -7 | Estado inválido (contêineres abertos, já em execução etc.) |
| -11 | Capacidade excedida |
| -12 | Tempo limite |

IDs de eventos são únicos por janela: 1–2147483647. `show()` confirma apenas inicialização do processo, não desenho; consulte status/wait. `capture()` exige caminho novo, PNG completo e estado de construção; valide o resultado.

## Cobertura e limites de integração

| Recurso Mocida | @uikit hospedado | Limite |
| --- | --- | --- |
| Controles e layout estático | Construtor e propriedades documentados acima | Renderização depende do backend e da versão Mocida. |
| Scene3D estático | Construtor tipado com renderer nativo estrito | Perfis avançados e mapas requerem renderer D3D12 compatível. |
| Âncoras por ponteiros, HWND, GPU/Canvas custom | Não transportados pelo broker | Use declarativo ou vínculo de baixo nível. |
| Gestos, teclado, FileDrop, texto ao vivo, callbacks e timers arbitrários | Não retornados pelo protocolo atual | Eventos limitados a botão, slider inteiro e seleção de tab/segmento. |
| WebView e vídeo | Configuração estática, onde o renderer suporta | Sem ponte para DOM/JS, manipulação de mídia ou callbacks externos. |
| SignalBridge | Sinais inteiros, booleanos e texto, por ID ou nome | [Guia SignalBridge](native-uikit-signal.md); mesma API normal nos cinco caminhos. |
| desktop_glass | Vidro desktop gerenciado no Windows via `DesktopGlass` | Native AOT com host de vidro compatível; mesma API nos backends complementares. |
| Caminho estrito Win32/GTK/AppKit | Subconjunto de documentos aceita preflight nativa | Configure renderer/backend compatível; builder não é prova de GUI nativa. |

A API MUI completa também possui árvores dinâmicas, views e imports, reatividade, comandos e eventos específicos; precise de uma dessas funcionalidades, use um documento MUI real ou o host vinculado. Não tratamos props não suportadas como implementadas.

## SignalBridge (Native AOT e outros backends)

Com o renderer compatível **mui-signal-host**, declare sinais com os métodos acima. `bind(window,id)` seleciona um sinal; `get_i32()` retorna SignalRead com `ok()`, `status()` e `value()`; `set_i32(value)` retorna status 0 apenas após o renderer confirmar a atualização real. A ponte usa IPC tipado, não um valor local simulado ou ponteiro Rust emprestado. [Configuração, protocolo e limites](native-uikit-signal.md).

Use `get_bool()` e `set_bool(value)` para sinais 0/1. `get_string()` retorna `SignalText` com `ok()`, `status()`, `text()` e `close()`; não precisa de Buffer. `set_string(value: &str)` envia até 4096 bytes UTF-8. `get_string_into(out: Buffer)` permanece como alternativa nos perfis Astra. `bind_named(window, name)` de `SignalBridge` ou `bind(window, name)` de `NamedSignalBridge` oferece os mesmos métodos para sinais nomeados. Libere o nome com `close()` ao terminar, sem fechar a janela.

**Validação:** 29 verificações de sinais numerados e 26 de sinais nomeados passaram com a mesma fonte em Native AOT hospedado, VM, VM owned, JIT e Rust gerado. O host de teste confirma IPC real; não comprova pixels da GUI.

### Sinais de um arquivo MUI existente

Use `Window::open_mui("panel.mui")`, confira `valid()` e chame `show()`. A árvore declarada no arquivo é carregada pelo renderer, não reconstruída pelo builder. Não use o builder para alterar essa árvore. O arquivo deve ser confiável e o renderer precisa implementar os comandos de sinais por nome (`GETN`, `SETN`, `GETSN`, `SETSN`); a abertura do arquivo não comprova suporte a essas operações. A captura PNG não é suportada nessa rota.

| Assinatura | Comportamento |
| --- | --- |
| `get_named_i32(name: &str) -> SignalRead` | Lê um sinal inteiro declarado no MUI; confira `ok()` antes de usar `value()`. |
| `set_named_i32(name: &str, value: int) -> int` | Atualiza um inteiro i32; zero somente após confirmação do renderer. |
| `get_named_string(name: &str) -> SignalText` | Lê texto gerenciado; confira `ok()` e libere com `close()`. |
| `get_named_bool(name: &str) -> bool` | Lê booleano 0/1; confira o resultado inteiro para distinguir falha. |
| `set_named_bool(name: &str, value: bool) -> int` | Atualiza booleano e retorna status confirmado. |
| `get_named_string_into(name: &str, out: Buffer) -> int` | Alternativa Astra com Buffer; retorna bytes escritos ou erro negativo. |
| `set_named_string(name: &str, value: &str) -> int` | Envia texto UTF-8 de até 4096 bytes; zero após confirmação. |

Nomes de 1 a 64 bytes seguem identificadores ASCII, começando por letra ou `_`. Verifique os códigos de retorno; sinal desconhecido falha explicitamente. O renderer compatível é obrigatório. [Veja a configuração e exemplos de SignalBridge](native-uikit-signal.md).

## Integração avançada Mocida no mesmo processo

Um projeto com backend Rust e `syntax = "precise"` pode importar as APIs
**reais** do host do Mocida:

```mikasa
import { SignalBridge } from @uikit
func void update(bridge: &mut SignalBridge<'_>) {
    bridge.set_i32("count", bridge.get_i32("count") + 1)
}
```

No Windows, com a feature Cargo `desktop-glass` do Mocida habilitada:

```mikasa
#[cfg(windows)]
import { desktop_glass } from @uikit
```

Essas importações viram `use mui_runtime::native::{...};` no Rust e exigem
a fonte/SDK compatível do Mocida. Declare a dependência explicitamente em
`properties.kson`, ajustando o caminho para seu checkout:

```kson
syntax = "precise"
$dependencies
    mui-runtime = { path = "../mocida/mocida-rs/mui-runtime", features = ["desktop-glass"] }
```

O `SignalBridge<'_>` é emprestado pelo callback síncrono
`native::Options::on_tick` do host Mocida. Lê e escreve os sinais reais
(`get`, `get_i32`, `set`, `set_i32`, `keep_animating`); não fabrique uma
instância nem retenha a referência emprestada após o callback. O módulo
`desktop_glass` é o glass sobre o desktop real, específico do Windows
(não é o fundo comum da janela). Usa o HWND real e captura do desktop;
ative somente em experiências desktop confiáveis e autorizadas pelo usuário.
A importação por si só não captura nada. A API depende da biblioteca
compatível no Windows e da feature habilitada.

O construtor `Window` documentado aqui usa um processo separado. Seu protocolo
limitado de eventos não pode transferir HWND, uma referência mutável emprestada
ou callback do host entre processos. As duas importações novas **não** são APIs
Astra VM/JIT/Native AOT hospedado e não possuem fallback SDL nem simulado;
um projeto Precise Cargo deve fornecer a dependência nativa compatível.
Inversamente, o construtor hospedado não vira implicitamente a API no mesmo
processo em código Precise.

| API real | Descrição |
| --- | --- |
| `get(name: &str) -> Option<&str>` | Valor emprestado do sinal, ou None. |
| `get_i32(name: &str) -> i32` | Converte o sinal em inteiro; 0 se ausente/inválido. |
| `set(name: &str, value: impl Into<String>)` | Altera sinal de texto no host. |
| `set_i32(name: &str, value: i32)` | Altera sinal inteiro. |
| `keep_animating()` | Mantém o timer de animação composta ativo no próximo quadro. |
| `desktop_glass::follow(window: isize, on_change: fn())` | Acompanha HWND real; requer módulo Windows. |
| `desktop_glass::stop()` | Para acompanhamento. |
| `desktop_glass::regions() -> Vec<Region>` | Regiões de glass publicadas pelo host. |
| `desktop_glass::backdrop() -> Option<Backdrop>` | Backdrop disponível, quando houver. |

Consulte o [código do host Mocida](https://github.com/liy77/mocida/blob/main/mocida-rs/mui-runtime/src/native.rs) e o [módulo desktop_glass](https://github.com/liy77/mocida/blob/main/mocida-rs/mui-runtime/src/native/desktop_glass.rs) para as APIs de captura/pintura de baixo nível, que pertencem ao renderer, não ao construtor Window.

## Captura reproduzível

O exemplo [uikit_window.mika](../../examples/native/uikit_window.mika) gera um PNG de 580 × 440 com texto, botão, retângulo, contador, switch, slider e campo de entrada reais. Execute em pasta sem uikit-preview.png e com o renderer configurado. [Veja a captura Windows Direct3D12](https://liy77.github.io/mikasa/assets/uikit-preview.png).

```sh
mikasa run --services examples/native/uikit_window.mika
```

Validação de 24/12/2026, Windows x86-64 com Direct3D12: a VM, o AOT PE hospedado e o Rust gerado executaram o mesmo exemplo com 15 verificações verdadeiras; os três PNGs foram idênticos byte a byte (14.207 bytes; SHA-256 `8033417c721eda04752436c8d84ec048acf28c7eee51c71c57801bffc4ea4c70`). Não é um teste de desempenho nem de outros renderers.

Esse caminho inclui inicialização do renderer, GPU, oito frames, codificação PNG e encerramento do host; não mede apenas criação de widgets. Nenhum ganho sobre Rust ou Blood é alegado sem medição comparável.

A API ampliada abaixo expõe controles comuns. Animações/cenas arbitrárias, reconfiguração após show(), callbacks em closures Mikasa e leitura de texto continuam fora do escopo. Para esses casos use a API existente de host/renderer MocidaUI. O contador, switch e slider interagem dentro da árvore real de widgets; não simulam callbacks no Mikasa.

[Dashboard tipado](../../examples/native/uikit_dashboard.mika) · [Fixture histórica exata do benchmark](../../tests/fixtures/uikit_dashboard_benchmark.mika) · [Exemplo interativo de eventos](../../examples/native/uikit_events.mika).

[Abra a captura real do dashboard ampliado](https://liy77.github.io/mikasa/assets/uikit-dashboard.png) (640 × 620, Windows Direct3D12).

Validação da expansão (25/12/2026, Windows x86-64): 22 verificações de builder em VM, owned VM e AOT PE; 24 verificações do dashboard e PNG idêntico em VM, owned VM, PE, ELF via WSL com broker Windows e Rust gerado. O teste de eventos `scripts/test-uikit-events.ps1` usa a automação do renderer Mocida (`MOCIDA_SCRIPT`) sem mover o mouse do sistema: botão 42/1, slider 43/82, aba 44/1 em VM, owned e PE. O script não confirma o backend da interface; esses eventos e capturas Direct3D12 não comprovam UI Win32 sem SDL. O JIT não foi executado nesta rodada.

![Dashboard real renderizado pelo MocidaUI](https://liy77.github.io/mikasa/assets/uikit-dashboard.png)

## Vidro líquido sobre a área de trabalho (Windows)

Use a classe gerenciada `DesktopGlass` ou o construtor de compatibilidade
`desktop_glass` de `@uikit`:

```mikasa
import { DesktopGlass } from @uikit
func main() {
    glass = DesktopGlass::new(80,120,420,140)
    glass.radius(24)
    if glass.show() == 0 { glass.wait(5000) }
    println(glass.status())
    glass.close()
}
```

É uma janela sobreposta Win32 própria do aplicativo, transparente ao clique,
num retângulo fixo de pixels físicos da tela. Não se conecta a janelas
arbitrárias, não substitui o renderizador de `Window` nem expõe HWNDs nativos
ou pixels capturados. Usa o Windows.Graphics.Capture de desktop_glass do
Mocida para acompanhar o conteúdo atrás **da própria sobreposição** e
pintar o material refrativo real. Os pixels ficam no processo renderizador;
o Mikasa recebe somente status. `show` confirma sucesso após pintar uma
imagem real e concluir UpdateLayeredWindow. Não há fallback SDL, efeito
opaco aproximado ou sucesso simulado.

O host `mui-glass-host` está disponível como [patch reproduzível para Mocida 2ef7eaa](../../scripts/mocida-desktop-glass-host-2ef7eaa.patch); confira a aplicação com `git apply --check` e compile o renderer compatível separadamente:
`cargo build -p mui-dev --release --features native-desktop-glass --bin mui-glass-host`
no workspace Rust do Mocida. Configure `MUI_GLASS_HOST_BIN` com o executável,
ou coloque-o ao lado do SDK, em `MOCIDA_RS_DIR/target/release` ou PATH.
`available()` verifica o Windows e a presença do executável, não a permissão
de captura nem a apresentação do primeiro quadro. A API foi projetada para Native AOT hospedado e também pode ser usada na VM, VM owned, JIT opcional e Rust gerado. A checagem de tipos do host Windows passou. A fixture de host indisponível passou nos cinco caminhos. A apresentação real em uma sessão Windows ainda precisa ser validada.
AOT freestanding não inicia processos gráficos. No Linux/macOS retorna -13,
mesmo com executável configurado. No Windows é necessária uma sessão de
captura compatível e conteúdo real disponível atrás da janela; captura
bloqueada ou ausente produz falha explícita.

Coordenadas -32768..32767, dimensões 1..2048 com até 1.048.576 pixels,
raio 0..metade da menor dimensão e no máximo quatro sobreposições por
execução UI. O raio só é alterável antes de mostrar (`radius(value)`). `status()`: 0
configurado, 1 renderizador ativo após primeira apresentação, 2 encerrado
normalmente, -1 falha, -2 handle inválido/expirado, -3 geometria inválida,
-7 estado inválido, -11 capacidade, -12 tempo esgotado, -13 plataforma ou
renderizador indisponível. `wait(ms)` respeita o limite temporal do UIKit,
retornando -12 se o renderizador continuar ativo. Encerre com `close()` ou
na finalização da execução; o processo depende do pipe do aplicativo.
Nenhum pixel é retornado por essa API. O import Precise do módulo
desktop_glass real do Mocida continua sendo outra interface de host Rust.

## Viewports Scene3D nativos

O 3D programático usa declarações Scene3D reais do Mocida e seu host
gráfico desktop **nativo estrito**, não imagem plana, simulação web ou
fallback SDL. O programa constrói uma cena tipada; o renderer externo
Mocida controla o contexto GPU e apresenta a viewport.

```mikasa
import { Window, Scene3D, Camera3D, Material3D, Shadow3D, Color } from @uikit

func main() {
    window = Window::new("Native light",640,480)
    scene = Scene3D::withShadows(320,Color::rgb(20,27,42),Shadow3D::planar())
    _camera = scene.camera(Camera3D::new(0,-80,0,0,-18,100))
    _floor = scene.plane(0,45,-295,295,Material3D::new(Color::rgb(156,169,190)))
    _cube = scene.cube(-20,-5,-235,70,Material3D::caster(Color::rgb(241,94,69)))
    _light = scene.directionalLight(550,1000,350,75,Color::rgb(255,248,232),true)
    _attach = window.addScene(scene)
    status = window.show()
    if status == 0 { _wait = window.wait(120000) } else { println(status) }
    _close = window.close()
}
```

Rode o [exemplo completo](../../examples/native/uikit_scene3d.mika) com
`mikasa run --services examples/native/uikit_scene3d.mika`. Configure
`MUI_DEV_BIN` para um `mui-dev` compatível compilado com `native-scene3d`.
O construtor também está disponível na VM, VM verificada, JIT e Rust
gerado. AOT independente não consegue abrir o renderer.

| Operação | API tipada |
| --- | --- |
| Perspectiva / 2.5D | `Scene3D::new(height,background)` (perspectiva sem iluminação); `withShadows(height,background,mode)`; `scene25D(height,background,mode)` |
| Câmera estática | `scene.camera(Camera3D::new(x,y,z,yaw,pitch,zoomPercent))`. Eixo Y do Mocida aponta para baixo; ângulos em graus; zoom 2–1000% |
| Geometria e material | `cube(x,y,z,scale,material)`, `pyramid(x,y,z,scale,material)`, `plane(x,y,z,scale,material)` com posição/escala e `Material3D::new(color)` ou `caster(color)`; `mesh(shape,x,y,z,scale,yaw,pitch,roll,material)` |
| Modelos e texturas | `model(path,x,y,z,scale,material)`, `texturedModel(obj,png,x,y,z,scale,material)`. OBJ/GLB locais confiáveis regulares (8 MiB cada) e PNG albedo do OBJ (2 MiB); total 16 MiB por cena/janela, decodificação e checagem pelo Mocida. O host prepara cópias com nomes seguros e as remove. |
| Iluminação | `directionalLight(dxMilli,dyMilli,dzMilli,intensityPercent,color,castsShadow)`; `pointLight(x,y,z,radius,intensityPercent,color,castsShadow)`; `spotLight(x,y,z,dxMilli,dyMilli,dzMilli,radius,angle,intensityPercent,color,castsShadow)`. Direção 1000 = 1,0; intensidade 100 = 1,0. |
| Superfície avançada / postFX | `Material3D::pbr(color,roughnessPercent,metallicPercent,opacityPercent,castsShadow)`; `postProcess(bloom,threshold,exposure,toneMap,ssao,ssr,focus,dof)` em percentuais exceto focus (unidades do mundo). Perfil D3D12 avançado no Windows, não promete PBR completo. |
| Ciclo de vida | `status()` / `valid()`: 0 editável/incompleta, 1 pronta para anexar; `addScene(scene: Scene3D)` consome a descrição em sucesso (0). `scene.close()` descarta descrição não anexada. Falhas preservam a descrição. Até 16 descrições, 8 viewports/janela, 128 declarações por cena e 8 luzes. |

### Escolha explicitamente a técnica de sombra

- `Shadow3D::none()`: geometria opaca sem iluminação.
- `Shadow3D::planar()`: uma luz direcional estática com sombra, um plano
  horizontal receptor sem rotação e ao menos uma primitiva opaca projetora.
  A geometria projetada com teste de profundidade na GPU não é shadow map.
  É o caminho nativo limitado D3D12/Metal/Vulkan.
- `Shadow3D::dynamic()`: sombreamento avançado Win32/D3D12; point/spot lights,
  múltiplas luzes ou material/efeitos avançados acionam explicitamente o
  caminho estendido. As sombras dinâmicas usam raios/BVH do Mocida, não mapas.
- `Shadow3D::maps()`: mapa de profundidade direcional Windows/D3D12 com
  renderer upstream compatível. Declare a primeira luz via
  `scene.directionalShadowMap(dxMilli,dyMilli,dzMilli,intensityPercent,color,size,biasMicros,pcfRadius,strengthPercent)`.
  Tamanho 256/512/1024/2048; bias de profundidade 0–20000 milionésimos
  (1000 = .001), raio PCF 0–3, força 0–100%. Uma luz com mapa; nenhuma outra
  luz pode projetar sombras. Uma única viewport primária direta no layout
  padrão. Hosts MUI antigos não entendem essas propriedades: montagem nativa
  estrita deve falhar, sem substituir por planar/BVH ou SDL. O recurso
  separado `MOCIDA_VSM` do SDL Vulkan não é esse mapa de profundidade nativo
  e não é habilitado.

Exemplo de mapa de profundidade direcional: [uikit_shadow_map.mika](https://github.com/liy77/mikasa/blob/main/examples/native/uikit_shadow_map.mika). A implementação usa rasterização limitada na CPU e amostragem PCF na GPU D3D12; não é o atlas virtual Vulkan do SDL nem um passe de profundidade GPU. O renderer atualizado é obrigatório e o pacote SDK atual não deve ser considerado compatível sem verificação. Veja a [cena correspondente no Mocida](https://github.com/liy77/mocida/blob/main/mui/examples/native_scene3d_shadow_map.mui).

`show()` para Scene3D programático passa `--ui-backend native` e aguarda a
mensagem de prontidão do host nativo. Não considera um processo iniciado como
sucesso. O host com mapas precisa anunciar prontidão só após envio do mapa
e do primeiro quadro. Linux/macOS recusam perfis avançados/mapas com -13;
opções inválidas -3, handles inválidos -2, estado inválido -7, capacidade -11,
falha de inicialização/prontidão do renderer -1. O 3D estrito ainda não combina
o renderer SignalBridge ou a captura PNG oculta antiga: esses caminhos
retornam erros sem fallback. Não expõe HWND/dispositivo/textura brutos.
Animações, arquivos de shader custom e atualização de geometria dinâmica
continuam extensões declarativas/de baixo nível; este construtor tipado é estático.

Referências de implementação:
[host Scene3D nativo do Mocida](https://github.com/liy77/mocida/blob/1dce82437695893e283daba47b5fb13ce3d1e860/mocida/docs/NATIVE_SCENE3D_HOST.md),
[lowering de cena MUI](https://github.com/liy77/mocida/blob/1dce82437695893e283daba47b5fb13ce3d1e860/mocida-rs/mui-runtime/src/native/scene.rs)
e [sombras virtuais separadas](https://github.com/liy77/mocida/blob/1dce82437695893e283daba47b5fb13ce3d1e860/mocida/docs/VIRTUAL_SHADOWS.md).
Testes do construtor/serialização não são capturas nem medições de GPU;
a apresentação real dos mapas/PCF precisa ser testada numa sessão
Windows com renderer compatível.

### Containers aninhados tipados

`Grid::new(columns,gap,cellHeight)`, `Scroll::new(width,height,gap)`,
`ListView::new(width,height,itemHeight)` e
`TabBar::new(width,height,selected,eventId)` produzem layouts aninhados reutilizáveis.
Passe para `app.begin(layout)` e encerre com `app.end()`.
`TabItem::new(label)` é um descritor de uso único dentro de TabBar.
A raiz `app.layout(...)` continua aceitando apenas HStack, VStack ou ZStack.
As factories usam as rotas verificadas existentes do construtor de documentos
Mocida; a disponibilidade do renderer e suporte de cada plataforma permanecem.

## Atalhos para eventos e progresso

- `tryPollEvent()` chama `pollEvent(0)` e retorna o mesmo ID de evento ou estado sem esperar.
- `progressPercent(value, width, height)` usa máximo de 100. Valores fora de 0–100 retornam `-3`.
