# Texto UTF-8 e pequenos dicionários

[English](../en/portable-utf8-map.md)

Literais imutáveis e parâmetros string aceitam `s.byte_len()` e `s.byte_at(i)` na VM de fonte, VM verificada, AOT x86-64, JIT e Rust gerado. Cada byte é um inteiro de 0 a 255, inclusive NUL. Índices negativos ou a partir do fim retornam -1, sem truncar ou causar panic. Esses métodos não oferecem uma String nativa própria e expansível.

Copie `std/utf8.mika` para o projeto e importe o arquivo. Use `utf8_boundary(text, offset)` para testar o limite de um caractere, `utf8_scalar_at(text, offset)` para ler o ponto de código ou -1 e `utf8_find_from(text, needle, start)` para encontrar o deslocamento exato em bytes ou -1. Os três operam sobre texto imutável sem alocar substrings.

Para criar um buffer mutável, `utf8_copy_span(text,start,end)` copia um intervalo alinhado de até 65.536 bytes ou devolve um vetor vazio se inválido. `utf8_push_scalar(&mut bytes,codepoint)` acrescenta um escalar UTF-8 inteiro; se o escalar for inválido ou faltar capacidade, nada muda. Teste antes com `utf8_can_push_scalar(&bytes,codepoint)`. O buffer é um Vec<int> com um inteiro por byte; escrever diretamente no vetor pode invalidar o UTF-8.

Em dados próprios, `utf8_bytes_scalar_at(&bytes,i)` decodifica a sequência no índice de byte i (usize) ou retorna -1, sem validar o restante. Já `utf8_bytes_scalar_count(&bytes)` valida o vetor inteiro e devolve a contagem de escalares Unicode, zero para vazio ou -1 na primeira sequência inválida. Nenhuma das operações aloca memória nem limita a leitura a 64 KiB. São rejeitados inteiros fora da faixa de bytes, continuações isoladas, sequências truncadas, codificações excessivamente longas, substitutos e valores acima de U+10FFFF. NUL é válido.

Para identificar onde o UTF-8 deixa de ser válido, use `utf8_bytes_first_invalid(&bytes)`. O retorno é o deslocamento em bytes, contado a partir de zero, onde a primeira sequência malformada inicia, inclusive se o problema for um byte de continuação que falta ou não é válido. `-1` significa que o vetor é válido, inclusive se estiver vazio ou contiver NUL.

`utf8_append_bytes(&mut dst,&src)` acrescenta todo o buffer de origem, distinto do destino. Nada muda se a origem for inválida ou o resultado exceder 65.536 bytes. A origem é validada antes da escrita; o destino existente **não** é revalidado. Comece com destino válido ou valide-o antes. Para testar o sucesso antes da mutação, use `utf8_can_append_bytes(&dst,&src)`. Para acrescentar parte de um texto imutável, copie primeiro com `utf8_copy_span`.

Após importar o módulo:

```text
mut message = utf8_copy_span("Hi:",0,3)
suffix = utf8_copy_span("🦜",0,4)
utf8_append_bytes(&mut message,&suffix)
println(message.len(), utf8_bytes_scalar_count(&message))  // 7 4
println(utf8_bytes_scalar_at(&message,3))                   // 129436
```

Para percorrer dados válidos, avance o índice em bytes por `utf8_scalar_width(cp)` após cada escalar: a largura vale de 1 a 4 para escalares Unicode e 0 nos demais casos. Escalares não equivalem a caracteres visíveis; marcas combinantes contam separadamente.

Copie e importe `std/bounded_map.mika` ou declare `type Map<K,V> = Vec<(K,V)>`. Comece com um vetor tipado vazio. `map_put(key,value)` insere ou substitui e só devolve false se uma nova chave ultrapassar 4.096 entradas. `map_has(key)` testa a presença; `map_get_or(key,fallback)` lê sem inserir. Chave e valor alternativo são avaliados uma vez por chamada. Use `.len()` para contar entradas. Os backends de verificação e nativo aceitam int e bool tanto como chave quanto como valor, mas não aceitam chaves string, hashing ou valores struct arbitrários. A representação é transparente: escritas diretas no vetor ignoram as regras de tamanho e unicidade. Use os métodos de mapa para preservá-las. As chaves são comparadas por igualdade exata na ordem de inserção; a busca é O(n), sem ordenação ou sementes de hash.

Veja o [programa portável](../../examples/mikasa/utf8-map.mika).
