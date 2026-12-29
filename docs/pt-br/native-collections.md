# Coleções genéricas nativas
[English](../en/native-collections.md)

O módulo nomeado `generic_collections` adiciona coleções tipadas ao
backend nativo direto do Mikasa (Windows PE e Linux ELF x86-64).
São algoritmos em Mikasa usando o heap de vetores verificado, sem chamadas
Rust, ponteiros do host, dependência do runtime Rust ou fallback para a VM.
Os argumentos de tipo são especializados explicitamente. Os tipos nativos
suportados são **int e bool**, inclusive as quatro combinações de chave/valor.

```mika
import { HashMap, hashmap_int_new, hashmap_int_insert, hashmap_int_get } from @generic_collections
import { VecDeque, deque_new, deque_push_front, deque_front } from @generic_collections

func main() {
    mut counts: HashMap<int,bool> = hashmap_int_new::<bool>(false)
    counts = hashmap_int_insert::<bool>(counts, 42, true)
    match hashmap_int_get::<bool>(&counts, 42) {
        Ok(value) => { println(value) }
        Err(code) => { println(code) }
    }

    mut queue: VecDeque<int> = deque_new::<int>(0)
    queue = deque_push_front::<int>(queue, 7)
    match deque_front::<int>(&queue) {
        Ok(value) => { println(value) }
        Err(code) => { println(code) }
    }
}
```

Compile e execute [o exemplo completo](../../examples/native/generic_collections.mika):

```sh
astra native examples/native/generic_collections.mika --target linux-x86_64 -o collections
./collections
astra native examples/native/generic_collections.mika --target windows-x86_64 -o collections.exe
```

## HashMap<K,V> e HashSet<T>

São tabelas hash reais, não dicionários com busca linear sobre todos os
elementos. Chaves int usam endereçamento aberto, hash determinístico por
dígitos na base da capacidade, sondagem linear de colisões e marcas de remoção
(tombstones). A capacidade inicia com oito buckets e cresce geometricamente
antes de 75% de ocupação viva. Chaves bool têm apenas dois valores; o hash
identidade escolhe um dos dois buckets. Inserir uma chave existente substitui
o valor sem aumentar o tamanho. Inserção no conjunto é idempotente.

- `hashmap_int_new::<V>(fill)` e `hashmap_bool_new::<V>(fill)` criam tabela vazia.
  O nome distingue o tipo da chave; `V` pode ser int ou bool.
- `hashmap_int_insert::<V>(map,chave,valor)` e `hashmap_bool_insert::<V>(...)`
  consomem e devolvem a tabela atualizada, permitindo expansão.
- `hashmap_int_get::<V>(&map,chave)` e `hashmap_bool_get::<V>(...)` devolvem
  `Result<V,int>`; Err(1) indica ausência. Use match explícito em AOT.
- `hashmap_int_contains::<V>(&map,chave)` e `hashmap_bool_contains::<V>(...)`
  devolvem bool.
- `hashmap_int_len::<V>(&map)` e `hashmap_bool_len::<V>(...)` devolvem int.
- `hashmap_int_remove::<V>(&mut map,chave)` e `hashmap_bool_remove::<V>(...)`
  atualizam a tabela; remover chave ausente não altera nada.
- `hashset_int_new()` e `hashset_bool_new()`, além dos respectivos
  `hashset_*_insert(set,chave)`, `hashset_*_contains(&set,chave)`,
  `hashset_*_len(&set)` e `hashset_*_remove(&mut set,chave)`.

O argumento fill inicializa espaços reservados tipados; não representa uma
entrada nem o retorno da consulta de chave ausente. O hash é determinístico,
não tem proteção contra colisões adversariais e não é criptográfico.
Não dependa de uma ordem de iteração.

## VecDeque<T>

`deque_new::<T>(fill)` cria um buffer circular vazio de int ou bool.
A capacidade dobra quando necessário. Inserir em qualquer ponta consome a
fila e devolve o novo proprietário. Remoções recebem empréstimo exclusivo e
descartam o elemento, por causa da ABI atual de empréstimos de vetores nativos.
Consulte a ponta antes de remover quando precisar do valor.

- `deque_push_front::<T>(fila,valor)`, `deque_push_back::<T>(fila,valor)`
- `deque_pop_front::<T>(&mut fila)`, `deque_pop_back::<T>(&mut fila)`
- `deque_len::<T>(&fila)`
- `deque_get::<T>(&fila,indice)`, `deque_front::<T>(&fila)`,
  `deque_back::<T>(&fila)`: `Result<T,int>`, Err(1) se vazio/fora dos limites.

## ScalarIterator<T>

O iterador possui uma cópia explícita e tipada dos dados de um vetor escalar
emprestado. O cursor evita referências pendentes e não copia os dados a
cada passo. Não é um trait object nem iterador lazy emprestado do Rust.

- `iterator_new::<T>(&valores,fill)`
- `iterator_has_next::<T>(&cursor)`, `iterator_remaining::<T>(&cursor)`
- `iterator_current::<T>(&cursor)`: Result; Err(1) quando esgotado
- `iterator_advance::<T>(&mut cursor)`: Unit, não altera cursor esgotado
- `iterator_count_equal::<T>(&valores,alvo)`, `iterator_position::<T>(&valores,alvo)`,
  `iterator_collect_equal::<T>(&valores,alvo)` para contagem, busca e coleta tipadas.

## Ownership e limites

Os aliases transparentes baixam para vetores de pares tipados, preservando
o tipo lógico do par em argumentos possuídos e emprestados. Empréstimos
compartilhados não podem alterar dados; empréstimos exclusivos impedem
acessos conflitantes; moves invalidam o antigo proprietário e o heap nativo
libera a alocação ao final. Use as APIs, não construa ou edite diretamente
as linhas internas: aliases não são tipos nominais. O crescimento respeita
os limites do heap de vetores (256 MiB por alocação, 768 MiB no total).
Esgotar o limite produz diagnóstico do runtime, sem perder uma inserção
silenciosamente.

As especializações de tipo nativas são explícitas e restritas a int e bool.
Chaves arbitrárias, traits de hash/igualdade definidos pelo usuário,
floats, strings, objetos, traits Iterator baseados em closures gerais e
métodos idênticos aos do Rust **não** são garantidos. Uma chamada tipada
inválida é recusada, sem trocar de backend. No transpiler existe uma
implementação separada usando `std::collections`; o compilador nativo nunca
invoca essa implementação.

O exemplo completo tambem foi transpilado, compilado pelo Rust e executado: as 27 linhas coincidiram com PE, ELF, VM e bytecode.

## Algoritmos nativos ampliados de coleções

O [exemplo de conformidade independente](../../examples/native/collections_expanded.mika)
também exercita as importações nomeadas abaixo:

| Biblioteca | Operações |
| --- | --- |
| @collections | upper_bound_ints, count_sorted_ints, is_sorted_ints, merge_sorted_ints |
| @iter | last_position, sum_checked, collect_equal, collect_between |
| @slice | compare_ints, find_subsequence_ints |
| @array | array_fill_ints, array_reverse_ints |
| @vec | vec_replace_range_ints, vec_retain_not_equal_ints, vec_rotate_left_ints |
| @option | option_positive_int, option_find_int |
| @result | result_require_positive, result_require_index |
| @default | default_int_or, default_bool_or |
| @ops | ops_ceil_div, ops_divisible |
| @generic_collections | iterator_collect_not_equal, iterator_reset, iterator_skip, deque_is_empty, deque_clear |

Os limites de busca exigem entradas crescentes; merge é linear e upper bound
é logarítmico. A busca de fatia encontra a primeira ocorrência contígua,
inclusive zero para uma sequência vazia; custo O(n*m) no pior caso.
Preenchimento e inversão consomem o array, preservando o comprimento.
A substituição de vetor copia o intervalo semiaberto [start,end) para um novo
resultado e não modifica as entradas. A rotação aceita contagem não negativa
módulo o comprimento. Operações verificadas de vetor/array retornam Err(1) por
limites inválidos e Err(2) por saída acima de 65.536 elementos. A soma retorna
Err(1) em overflow com sinal. A divisão ceil arredonda para o infinito
positivo; divisibilidade retorna Ok(1) ou Ok(0), e divisor zero retorna Err(2).
Os auxiliares de valor padrão escolhem fallback somente quando absent é true.
Iteradores tipados suportam int/bool; skip limita a quantidade aos itens
restantes e ignora contagens negativas. Deque clear mantém a alocação e
remove o conteúdo lógico da fila.

Compile e execute sem broker de serviços:

```sh
mikasa build --target linux-x86_64 examples/native/collections_expanded.mika -o collections
./collections
mikasa build --target linux-x86_64 examples/native/collections_deque_expanded.mika -o deque
./deque
mikasa run --backend vm examples/native/collections_expanded.mika
```

O exemplo principal imprime 34 verificações true e o [exemplo deque](../../examples/native/collections_deque_expanded.mika) imprime 2. Um exemplo combinado na VM com ownership verificado ainda apresenta diagnóstico de sombreamento do dono; mantenha o teste deque separado nesse perfil. Essas operações verificadas de
linguagem não representam traits genéricas Rust nem callbacks arbitrários.
O suporte nativo mantém a representação escalar de coleções documentada.
