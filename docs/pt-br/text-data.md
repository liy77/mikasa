# Texto e vetores de inteiros com limites

[English](../en/text-data.md)

O módulo puro `text_data` funciona na compilação Rust do Mikasa e na VM do
Astra. Não lê arquivos, não inicia processos nem depende de bibliotecas
externas. O AOT nativo e o JIT do Astra não oferecem esse módulo. Para
operações portáveis sobre bytes, veja [`std/utf8.mika`](../../std/utf8.mika).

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
