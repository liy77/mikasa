# Automação de navegador — `@browser`

[English](../en/native-browser.md)

Controle um navegador Chromium instalado pelo Mikasa através de uma conexão nativa em Rust com o Chrome DevTools Protocol (CDP). Não depende de Node, de um processo Playwright, de download de navegador ou de perfis existentes. Chromium, Chrome e Edge são aceitos quando instalados e compatíveis com CDP. Via CDP, Firefox, WebKit, seletores específicos do Playwright e paridade completa de contextos ainda não estão disponíveis.

O host Rust de `@browser` também oferece `embedded_browser::Page::attach(tab, url, transport)` para aplicativos com navegador embutido. O aplicativo fornece um canal privado que valida a guia e o documento e implementa read, resolve e click. Cada clique exige uma função de aprovação. Esse adaptador não inicia o Firefox nem acessa perfis pessoais.

```mikasa
import { Browser, Page, Locator, BrowserValue } from @browser

func main() {
    browser = Browser::launch("edge")
    if !browser.valid() {
        println(browser.error())
        return
    }

    page = browser.new_page(5000)
    if page.navigate("https://example.com", 10000) == 0 {
        heading = page.locator("h1")
        result = heading.text(5000)
        if result.valid() { println(result.text()) }
        result.close()
        heading.close()
        page.screenshot("example.png", 5000)
    }
    page.close(5000)
    browser.close(5000)
}
```

Escolha `"chrome"`, `"chromium"`, `"edge"`, um comando confiável encontrado numa entrada absoluta do PATH ou o caminho absoluto do executável. `Browser::launch` usa modo headless e prazo de 10 segundos para iniciar. `Browser::launch_with_options(executable, headless, timeout)` pode abrir um navegador visível **novo e isolado**, nunca o navegador em que você já está logado.

## API

* **Browser**: `launch`, `launch_with_options`, `valid`, `status`, `error`, `new_page(timeout)`, `close(timeout)`.
* **Page**: `navigate(url, timeout)`, `wait_for_selector(css, timeout)`, `click(css, timeout)`, `type_text(css, text, timeout)`, `fill(css, text, timeout)`, `text(css, timeout)`, `attribute(css, name, timeout)`, `title(timeout)`, `url(timeout)`, `evaluate(expression, timeout)`, `screenshot(path, timeout)`, `locator(css)`, `close(timeout)`, `valid/status/error`.
* **Locator**: `wait_for_selector(timeout)`, `click(timeout)`, `type_text(text, timeout)`, `fill(text, timeout)`, `text(timeout)`, `attribute(name, timeout)`, `close()`, `valid/status/error`.
* **BrowserValue**: `valid()`, `status()`, `error()`, `text()` (string ou JSON serializado), `json()` (JSON serializado), `close()`. Valores precisam ser transferíveis por JSON; objetos JS remotos não são expostos.

Ações retornam zero no sucesso, valores negativos no erro. Os prazos estão em milissegundos, de 1 até 60.000. Esperas CSS verificam presença no DOM, não todas as condições de ação do Playwright; cliques usam eventos de ponteiro CDP reais, texto usa a entrada do navegador e fill seleciona o conteúdo editável primeiro. `evaluate` executa o JavaScript explícito na página: use apenas código confiável. Navegação aceita HTTP, HTTPS ou about:blank. Capturas PNG da área visível criam arquivo novo sem sobrescrever; caminhos relativos apontam para o projeto quando iniciado pelo Mikasa.

O host possui perfil temporário exclusivo, valida o endpoint CDP loopback, limita tamanhos de requisições e respostas e quantidade de handles, encerra só o próprio navegador e remove só o próprio perfil. Não desativa a sandbox do navegador. Requer navegador instalado e executável no host. Caminhos de execução: VM, VM com ownership, AOT nativo com serviços (`mikasa run --services`), Rust gerado e JIT opcional quando compilado com suporte. AOT independente não automatiza navegador sem o host de serviços.

## Formulários e resultados

Depois de abrir uma Page no seu aplicativo web, use locators independentes para os controles e leia resultados somente quando o status indicar sucesso:

```mikasa
name = page.locator("#name")
submit = page.locator("button[type=submit]")
if name.wait_for_selector(5000) == 0 {
    if name.fill("Mikasa", 5000) == 0 {
        submit.click(5000)
    }
}
message = page.text("#message", 5000)
if message.valid() { println(message.text()) }
else { println(message.error()) }
message.close()
name.close()
submit.close()

metric = page.evaluate("({width: innerWidth, height: innerHeight})", 5000)
if metric.valid() { println(metric.json()) }
metric.close()
```

Atributo inexistente retorna JSON `null`, diferente de falha da operação. Resultado JavaScript indefinido também vira JSON null. Valores que não cabem em JSON, como BigInt ou Infinity, falham explicitamente. Limites por serviço: oito instâncias de navegador, 64 páginas, 1.024 locators e 1.024 objetos de valor. Feche resultados e locators quando não forem mais necessários. JSON retornado tem limite de 64 KiB, mensagens CDP de 16 MiB e capturas usam a área visível nativa do navegador.

| Status | Significado |
|---|---|
| 0 | Ação bem-sucedida |
| -1 | Argumento ou prazo inválido |
| -2 | Executável do navegador não encontrado |
| -3 | Permissão do executável negada |
| -5 | Falha de E/S de processo/arquivo/rede |
| -7 | Handle inválido ou fechado |
| -8 | Prazo excedido |
| -9 | Limite de recurso/tamanho |
| -12 | Erro CDP, DOM ou JavaScript |

Uma falha ao iniciar preserva o erro no objeto Browser para inspeção e fechamento. Se `new_page` falhar, consulte o erro do Browser. Se uma ação da Page falhar, consulte `page.error()`; resultados de consultas possuem erro próprio. Um timeout ou conexão fechada não é motivo para repetir um clique que altera estado sem conferir o efeito anterior.

Os diagnósticos de timeout de navegação incluem a etapa do CDP (por exemplo `Page.navigate`, loader do frame principal ou `document.readyState`) e o tempo em milissegundos. A navegação pode ter chegado ao servidor mesmo após o prazo expirar; consulte a página ou o erro antes de decidir se inicia outra navegação.

## Controles e consultas do DOM

Page e Locator oferecem `hover`, `focus` e `scroll_into_view` com prazo em milissegundos. Em Page, passe primeiro o seletor CSS. Consulte `count`, `all_text_contents`, `input_value` e `is_visible` para obter um BrowserValue imediato. Leia `.json()` e chame `.close()` em cada resultado. Sem correspondência, os valores são 0, [], null e false, respectivamente. A visibilidade verifica dimensões e visibility, sem testar sobreposição ou opacidade. Para conteúdo dinâmico, use `wait_for_selector` antes. A leitura em lote usa um comando do navegador e mantém o limite de 64 KiB.
