# Texto e vetores de inteiros com limites

[English](../en/text-data.md)

O módulo puro `text_data` funciona no Rust gerado pelo Mikasa, na VM Astra, no AOT independente do Astra e no subconjunto JIT descrito abaixo. Não lê arquivos, não inicia processos nem exige dependências próprias.

| Função | Resultado |
| --- | --- |
| `scalar_count(text)` | Número de escalares Unicode, não grafemas nem bytes |
| `scalar_slice(text, start, end)` | Cópia do intervalo de escalares que inclui o início e exclui o fim |
| `utf8_to_bytes(text)` | Bytes UTF-8 como `Vec<int>` |
| `utf8_from_bytes(bytes)` | Texto, ou erro se um inteiro estiver fora de 0–255 ou o UTF-8 for inválido |
| `stable_unique_ints(values)` | Primeira ocorrência de cada inteiro, na ordem de entrada |

As funções retornam `Result<…, String>` e aceitam até 65.536 bytes em uma
string ou 65.536 itens em um vetor. Índices negativos, invertidos ou fora do
intervalo são rejeitados; um intervalo vazio em um índice válido é aceito.
A decodificação não insere caracteres de substituição. Se o UTF-8 for inválido,
o erro indica a posição do primeiro byte da sequência inválida, contando de zero.

Veja [o exemplo](../../examples/mikasa/text_data.mika). Depois de compilar as duas CLIs, execute a verificação na raiz do repositório para comparar o Rust gerado com a VM Astra. O script não executa AOT nem JIT:

```sh
node scripts/check-text-data.mjs path/to/mikasa path/to/astra
```

## AOT independente do Astra

No Windows x86-64 (PE) e no Linux x86-64 (ELF), `astra native` compila as cinco importações nomeadas de `text_data` sem processo auxiliar nem fallback para a VM. Consuma o resultado com `.unwrap()` imediato ou um `match` exaustivo de `Ok` e `Err`. Isso não habilita suporte a `Result` em geral no AOT. Textos criados em execução compartilham um limite de 1 MiB por processo. As importações nomeadas não são aceitas nos modos `--locked` e `--owned`. Veja os [limites do texto nativo](stdlib-data-io.md#texto-no-aot-independente).

Use um import nomeado, como `import { scalar_slice } from @text_data`. Não copie nem importe `std/text_data_native.mika` como arquivo: ele é um modelo interno do compilador e, sozinho, não produz os resultados de texto corretos.

Para checar a compilação, use `astra check ARQUIVO.mika --native --target windows-x86_64` (ou `linux-x86_64`) sem lock de fontes. `astra watch` ainda não resolve as importações do módulo embutido `text_data`, nem com `--once`. A checagem não executa o binário gerado.

Em qualquer um dos dois sistemas, execute a suíte nativa e confira se ela rodou pelo menos um teste:

```sh
cargo test --locked -p astra-vm --test native_text_data_cli
```

## JIT Astra verificado

Em um binário Astra compilado com `--features jit`, as cinco funções aceitam chamadas diretas seguidas de `.unwrap()` ou inspecionadas por um `match` exaustivo simples de `Ok` e `Err`. O subconjunto aceita operações verificadas com o texto ou vetor retornado, mas não passar `Result` arbitrário entre funções. `.unwrap()` encerra a execução em erro; para dados que podem falhar, prefira `match`.

Por execução JIT, strings geradas têm limite acumulado de 2 MiB de carga UTF-8 e 4.096 identificadores. Literais e vetores têm limites separados.

```sh
astra jit tests/fixtures/jit_text_data.mika
cargo test --locked -p astra-vm --features jit --test jit_text_data_cli
```
