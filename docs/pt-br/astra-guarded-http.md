# HTTP com autorização no Astra e no Mikasa

[English](../en/astra-guarded-http.md)

Use este perfil quando o host autorizar intencionalmente uma origem HTTP para
um script Mikasa. Ele não muda o comportamento das APIs antigas de rede e
processo nas execuções normais do Astra ou do Mikasa. As APIs legadas **não**
ganham proteção automaticamente: para scripts não confiáveis, aplique uma
política de execução independente.

Isto não é uma sandbox do sistema operacional, nem uma cota geral de CPU,
memória, saída, arquivos ou processos. O carregador lê um arquivo de código
escolhido pelo host e só aceita imports nomeados de alguns módulos de dados e
da função HTTP autorizada. Não resolve fontes, pacotes ou bridges indicados
pelo script. Recusa MocidaUI externo e artefatos compilados; também não
disponibiliza primitivas `std::` de acesso ao host, handles nem entrada.

## Autorize e chame a função

Quem escolhe uma origem é o launcher confiável, não o script. Para um teste local:

```sh
astra run-guarded --allow-http-origin http://127.0.0.1:8080 examples/mikasa/guarded-http.mika
```

Rode apenas contra um servidor local de teste sob seu controle. O endereço do
exemplo deve coincidir com a autorização da CLI. Sem autorização, a chamada
retorna o erro recuperável `http_denied` sem fazer a requisição.
`#[needs(net)]` é metadado estático, não permissão. `astra run` comum não
concede acesso a `http_guarded`.

`get_text(url, timeout_ms, max_bytes)` retorna `Result<Response, String>`.
Uma resposta recebida inclui o código HTTP, o indicador de sucesso e o corpo
UTF-8, mesmo para códigos fora da faixa 2xx, com exceção de 3xx, que é recusada.
O caminho e a consulta podem mudar dentro da origem autorizada. Só há GET.
O script não pode escolher cabeçalhos, credenciais, proxy, resolvedor ou outra
política TLS. Toda resposta 3xx é recusada antes de ler o corpo. As APIs legadas
de HTTP e processos não servem como alternativa nesse perfil.

- Devem coincidir o esquema, o hostname canônico e a porta efetiva. A origem
  autorizada não pode conter caminho diferente de `/`, consulta, fragmento nem
  credenciais. HTTP sem TLS só aceita endereço numérico de loopback.
- HTTPS confere o certificado e a identidade do host usando Rustls e raízes
  públicas incluídas no programa. Não busca certificados no sistema e não
  aceita uma CA privada. Para um hostname HTTPS, o host precisa informar o IP
  com `--http-connect-ip`. O hostname da URL continua sendo usado para a
  identidade TLS; não há fallback para o DNS do sistema. Cabe ao host
  averiguar se é apropriado autorizar aquele endereço.
- Redirecionamentos, novas tentativas automáticas, proxies e descompressão
  automática ficam desativados. Um servidor que enviar conteúdo comprimido é
  recusado.
- Limites: 1–30.000 ms por requisição, 1–1.048.576 bytes de corpo acumulado,
  URL de até 4.096 bytes e 16 tentativas por autorização do host. Um corpo
  acima do limite não é devolvido parcialmente. São limites de requisição e
  autorização, não um limite de duração do programa inteiro nem uma sandbox.
- Um único prazo assíncrono abrange conexão, negociação TLS, cabeçalhos e
  corpo. Um host incorporado pode acionar `HttpGrant::cancellation_flag()`
  para cancelar a tarefa HTTP em andamento. O sinal é conferido antes de
  começar e periodicamente durante a E/S; a interrupção do processo inteiro
  não é instantânea. Esse caminho síncrono da VM recusa execução dentro de
  um runtime Tokio que já esteja ativo.

Erros comuns incluem `http_denied`, `http_invalid_limits`, `http_deadline`,
`http_body_limit`, `http_redirect`, `http_cancelled`, `http_transport`,
`http_unsupported_encoding`, `http_invalid_utf8` e `http_request_budget`.
As mensagens de erro não incluem credenciais, URLs de requisição nem conteúdo
do servidor.

Scripts da VM podem usar `astra run-guarded`. O perfil separado de Rust gerado aceita um subconjunto deliberadamente menor:

```sh
mikasa run-guarded-rust --allow-http-origin http://127.0.0.1:8080 examples/mikasa/guarded-http.mika
```

Aceita um arquivo-fonte com apenas o import nomeado de get_text, uma função main sem argumentos e um único match com URL, timeout e tamanho literais. As alternativas Ok e Err sem condições só imprimem literais suportados, campos da resposta ou o texto do erro, com marcadores {} opcionais. Outro código é recusado antes de iniciar rustc ou fazer uma requisição. A rota não consulta o transpilador geral, configuração de projeto, hooks do Cargo, pacotes externos ou funções legadas de processo e rede. A compilação precisa de compilador e linker Rust confiáveis no PATH.

O processo nativo de Rust fica sem autorização própria ou biblioteca HTTP. Ele informa a solicitação ao Mikasa que o lançou, e esse processo intermedeia a mesma requisição limitada e devolve só o resultado. Omitir a autorização devolve http_denied sem rede. A autorização não vai para o código gerado nem para o ambiente dele. Não é um executável HTTP independente nem uma sandbox do sistema operacional.

## Perfil JIT explícito com autorização

Com um binário Mikasa compilado com a opção `jit`, use o mesmo arquivo de uma única chamada:

```sh
mikasa jit-guarded --allow-http-origin http://127.0.0.1:8080 examples/mikasa/guarded-http.mika
```

A fonte conferida é traduzida em Wasm e compilada em código de máquina por Wasmtime/Cranelift. O programa gerado faz uma requisição autorizada e escolhe os trechos de saída de acordo com o resultado. O código gerado só recebe a operação limitada e saída com limite; não acessa rede diretamente, processos, bibliotecas arbitrárias ou WASI. O processo host fica com a autorização, preserva o prazo, o limite de bytes e a origem dos perfis VM e Rust. Não usa interpretador, Cargo ou compilador Rust. Sem o recurso JIT, o binário recusa esse comando, sem fallback.

## Perfil AOT nativo hospedado explícito

No Windows ou Linux x86-64, o mesmo código fechado pode rodar com o emissor direto do Mikasa:

```sh
mikasa aot-guarded --allow-http-origin http://127.0.0.1:8080 examples/mikasa/guarded-http.mika
```

`mikasa run --allow-http-origin ORIGEM ARQUIVO` inicia o mesmo lançador. `mikasa run --guarded-http ARQUIVO` o executa negando toda requisição, e `mikasa build --guarded-http ARQUIVO` grava a imagem do processo, que não carrega autorização e não roda sozinha.

O processo nativo padrão é um PE no Windows e um ELF no Linux, ambos x86-64. No Windows, use `--wsl` só se quiser executar o ELF Linux no Ubuntu WSL instalado. Não há fallback se o alvo ou o WSL não estiver disponível.

O processo temporário se comunica por um pipe; não é um executável HTTP independente. Ele não tem autorização, URL, acesso à rede, runtime Rust ou Wasmtime. O processo Mikasa que o lança faz a requisição autorizada. O processo nativo recebe o status e o corpo UTF-8 em um buffer verificado de até 1 MiB e executa o ramo correspondente. Preserva quebras de linha e bytes NUL.

Não substitua os perfis explícitos por `mikasa run --backend rust` comum, `mikasa jit` sem autorização, AOT independente ou artefatos de ownership.
