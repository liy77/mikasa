# Coleções genéricas nativas
[English](../en/native-collections.md)

O módulo nomeado `generic_collections` adiciona coleções tipadas ao
backend nativo direto do Astra (Windows PE e Linux ELF x86-64).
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
