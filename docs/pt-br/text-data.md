# Texto e vetores de inteiros com limites

[English](../en/text-data.md)

O módulo puro `text_data` funciona no Rust gerado pelo Mikasa, na VM Astra e no subconjunto JIT descrito abaixo. Não lê arquivos, não inicia processos nem exige dependências próprias. O AOT direto do Astra não oferece esse módulo; veja [`std/utf8.mika`](../../std/utf8.mika) para operações portáteis com bytes.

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

Veja [o exemplo](../../examples/mikasa/text_data.mika). Depois de compilar as
CLIs, rode a verificação a partir da raiz do repositório:

```sh
node scripts/check-text-data.mjs path/to/mikasa path/to/astra
```

## JIT Astra verificado

Em um binário Astra compilado com `--features jit`, as cinco funções aceitam chamadas diretas seguidas de `.unwrap()` ou inspecionadas por um `match` exaustivo simples de `Ok` e `Err`. O subconjunto aceita operações verificadas com o texto ou vetor retornado, mas não passar `Result` arbitrário entre funções. `.unwrap()` encerra a execução em erro; para dados que podem falhar, prefira `match`. Isso não disponibiliza o módulo no AOT direto nem no perfil `--owned`.

Por execução JIT, strings geradas têm limite acumulado de 2 MiB de carga UTF-8 e 4.096 identificadores. Literais e vetores têm limites separados.

```sh
astra jit tests/fixtures/jit_text_data.mika
cargo test --locked -p astra-vm --features jit --test jit_text_data_cli
```
