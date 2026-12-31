# Bibliotecas atomic e sync

[English](../en/concurrency.md)

Os módulos são implementados com primitivas reais do Rust e estão disponíveis
no backend que transpila para Rust. O Mikasa Native tambem implementa atomics e sync nativos com API escalar. Não são simulados na VM.

- atomic: AtomicInt (AtomicI64, equivalente ao int), AtomicUInt, AtomicBool,
  tipos atômicos com diferentes larguras, AtomicPtr<T>, Ordering, fence e compiler_fence.
- sync: Arc, Weak, Mutex, RwLock, guardas RAII, Barrier, Condvar, Once,
  OnceLock, canais, threads, JoinHandle e spawn_with.

As operações new, load, store, swap, fetch_add, fetch_sub e compare_exchange
respeitam as ordenações Relaxed, Acquire, Release, AcqRel e SeqCst. Use a
ordenação permitida pela operação; combinações inválidas podem causar panic.
A adição/subtração atômica tem comportamento de wrap como no Rust.

```mikasa
import { AtomicInt, Ordering } from @atomic
import { Arc, spawn_with } from @sync

func int increment(counter: Arc<AtomicInt>) {
    for i in 0..1000 {
        counter.fetch_add(1, Ordering::Relaxed)
    }
    return 0
}

func main() {
    counter = Arc::new(AtomicInt::new(0))
    first = spawn_with(counter.clone(), increment)
    second = spawn_with(counter.clone(), increment)
    first.join().unwrap()
    second.join().unwrap()
    println(counter.load(Ordering::SeqCst))
}
```

O programa imprime 2000 após aguardar duas threads. spawn_with recebe o
valor possuído e uma função nomeada; o código Rust verifica Send e a vida
útil estática. Arc não torna dados arbitrários mutáveis ou seguros: use
atomics ou guardas de locks. Mutex e RwLock mantêm as regras de envenenamento
e soltura RAII. Canais e threads têm resultados reais para desconexão e panic.

Os tipos e threads do Rust acima são rejeitados na VM Astra, AOT direto,
JIT e ownership verificado; Native, VM e JIT oferecem o banco atômico e a API sync escalar a seguir. Não há promessa de ausência de deadlocks nem de suporte
do verificador de capacidades para efeitos opacos. Um arquivo local pode ser
importado por caminho explícito; os nomes simples atomic e sync são reservados.

`Ordering` possui cinco variantes reais do Rust: Relaxed, Acquire, Release,
AcqRel e SeqCst. Leituras aceitam Relaxed, Acquire e SeqCst; escritas aceitam
Relaxed, Release e SeqCst. A ordenação da falha de compare_exchange não aceita
Release nem AcqRel. Barreiras não aceitam Relaxed. `AtomicPtr<T>` é um ponteiro
atômico real sem propriedade do objeto apontado; a desreferência exige as
garantias de segurança do Rust. No AOT direto as sete operações originais permanecem SeqCst,
com rejeição explícita de Ordering, tipos genéricos e ponteiros.

[Exemplo completo](../../examples/mikasa/atomic-sync.mika).

O Mikasa Native também executa esse exemplo. Ele suporta um subconjunto desses tipos com valores `int`, descrito em [cobertura AOT](aot-stdlib-coverage.md).


## Banco atômico AOT direto (Linux/Windows x86-64)

O compilador nativo emite operações reais no hardware, sem chamar Cargo nem
um runtime Rust. São 64 células globais int de 64 bits por processo,
inicializadas em zero, alinhadas e armazenadas em memória gravável separada
e não executável. Os índices precisam estar entre 0 e 63 e são verificados
antes de acessar a memória.

atomic_load lê, atomic_store grava, atomic_swap troca e devolve o valor
anterior. atomic_fetch_add e atomic_fetch_sub retornam o valor anterior e
fazem aritmética com wrap. atomic_compare_exchange devolve bool indicando
se substituiu o valor esperado; atomic_fence emite a barreira.
A ordenação das sete funções originais é SeqCst: instruções XCHG, LOCK XADD, LOCK CMPXCHG ou MFENCE,
e leitura alinhada com barreira. As quatro funções adicionais `atomic_load_relaxed(index)`, `atomic_load_acquire(index)`, `atomic_store_relaxed(index,value)` e `atomic_store_release(index,value)` emitem MOV alinhado de 64 bits sem MFENCE/XCHG; o TSO de x86-64 fornece a semântica acquire/release. Não aceitam um argumento enum Ordering nem ponteiros.

As dez novas operações nomeadas ampliam a API para 21 funções. `atomic_fetch_and/or/xor/nand/min/max(index,value)` retornam o valor anterior, usando um ciclo CAS SeqCst real; min/max usam comparação i64 com sinal. `atomic_compare_exchange_value(index,expected,value)` devolve o valor observado mesmo quando a troca falha. `atomic_fence_acquire()`, `atomic_fence_release()` e `atomic_fence_acq_rel()` preservam a ordenação de instruções no x86-64 TSO sem MFENCE; `atomic_fence()` permanece SeqCst. O enum Ordering genérico continua restrito ao Rust. [Exemplo concorrente](../../examples/native/atomic_extended.mika).


```mikasa
import { atomic_load, atomic_store, atomic_fetch_add } from @atomic

func int add() {
    return atomic_fetch_add(0, 3)
}

func main() {
    atomic_store(0, 5)
    println(add())         // 5 (the previous value)
    println(atomic_load(0)) // 8
}
```

Use mikasa vm build --native main.mika, com alvo windows-x86_64 ou linux-x86_64.
O banco e compartilhado entre funcoes e threads do mesmo processo, nao entre
processos. Nao expoe ponteiros. As variantes genericas do Rust continuam
restritas a rota Rust. Locks de fonte nativos nao
aceitam esse banco. As operacoes sao efeitos, nao funcoes puras.

[Exemplo nativo](../../examples/native/atomic_bank.mika).

## Sincronizacao nativa direta (Mikasa Native x86-64)

Importe funcoes nomeadas de sync. O Astra emite threads reais do sistema
operacional: CreateThread/WaitOnAddress no Windows e clone/futex no Linux.
Cada um dos 64 slots de worker cria uma thread do sistema, com pilha própria,
na primeira vez em que é usado e a mantém em espera para os próximos spawns.
Assim, um novo spawn apenas entrega o trabalho a uma thread existente.
Nao ha transpilacao Rust nem interpretador.
O banco atomic acima e compartilhado pelas threads. O estado de sync fica em
um banco RW/NX separado e inacessivel ao usuario, com atomics SeqCst.

| Familia | Imports nativos |
| --- | --- |
| Threads | spawn(worker), spawn_with(input, worker), join(handle), yield_now(), current_thread_id() |
| Mutex | mutex_lock(slot), mutex_try_lock(slot), mutex_unlock(slot), mutex_get(slot), mutex_set(slot, value) |
| RwLock | rwlock_read(slot), rwlock_write(slot, value), rwlock_add(slot, delta), rwlock_read_lock/try_read_lock/read_unlock/read_get(slot), rwlock_write_lock/try_write_lock/write_unlock/write_get(slot), rwlock_write_set(slot, value) |
| Once e OnceLock | once_call(slot, input, worker), once_set(slot, value), once_get(slot), once_is_initialized(slot) |
| Barrier | barrier_wait(slot, parties) |
| Condvar | condvar_wait(slot, mutex_slot), condvar_notify_one(slot), condvar_notify_all(slot) |
| Canal FIFO limitado | channel_send(slot, value), channel_try_send(slot, value), channel_recv(slot), channel_try_recv(slot), channel_close(slot), channel_is_closed(slot) |
| Arc e Weak escalares | arc_new(value), arc_clone(handle), arc_get(handle), arc_drop(handle), arc_downgrade(handle), weak_clone(handle), weak_upgrade(handle), weak_drop(handle) |

- Ate 64 workers simultaneos alem da thread principal. Um worker nomeado
  recebe um int copiado ou nenhum parametro, e retorna int. join retorna o
  resultado e libera o slot. Cada spawn recebe um handle e um
  `current_thread_id()` novos, mesmo quando a thread do sistema é reutilizada.
  Handles antigos ou invalidos
  causam erro fatal. A saida do processo encerra workers nao aguardados.
- Cada familia baseada em slots possui 16 slots (0 a 15), inicializados em
  zero. Mutex e escritor verificam o dono pelo ID da thread; leitores
  registram a posse. Libere os locks explicitos. Try-lock retorna bool.
  rwlock_add retorna o novo valor com overflow verificado.
- once_set retorna se inicializou; once_call executa o inicializador int
  nomeado uma vez e devolve o valor publicado para todos os chamadores.
  once_get falha se vazio. Barrier e reutilizavel, aceita 1 a 65 participantes
  fixados na primeira chamada, e apenas o ultimo retorna true.
- condvar_wait solta o mutex possuido e readquire antes de retornar. Use
  sempre um predicado em loop. notify_one retorna se notificou um participante;
  notify_all retorna a quantidade notificada.
- Cada canal e uma FIFO de ate 16 mensagens int com multiplos produtores e
  consumidores. Send retorna false se fechado; try_send tambem se cheio.
  Receive retorna Result<int,int>: Err(1) significa vazio (try), Err(2)
  fechado e drenado. Close impede novos envios e preserva a fila.
- Arc possui um escalar imutavel, inclusive um numero de slot. Clone/drop
  explicitos controlam referencias fortes; downgrade/weak_clone/weak_drop
  controlam referencias fracas. weak_upgrade retorna uma referencia forte
  ou zero se expirou. Copiar o inteiro do handle nao retém uma referencia;
  libere exatamente uma por clone.
- Vetores e textos locais usam reservas atomicas de memoria. Referencias
  emprestadas, ponteiros arbitrarios, guardas Rust genericos e o estado
  compartilhado de arquivos/streams ainda nao podem cruzar workers.
  Nao ha RAII generico nem modelo Rust de panic/poisoning. Locks de fonte nativos nao aceitam sync; todos esses imports sao
  efeitos. Uma thread bloqueada espera ativamente por pouco tempo, cede a vez
  e depois dorme no kernel até o estado esperado mudar. Quem espera um lock
  cede cedo, e quem espera um canal (no Linux, também uma barreira ou condvar) insiste um pouco mais. Leituras de Arc de int
  ou bool não tomam lock. As esperas não garantem equidade nem ausência de deadlocks.

Execute [o exemplo nativo de sync](../../examples/native/sync.mika) com
`astra native examples/native/sync.mika -o sync.exe` no Windows ou
selecione o alvo Linux x86-64. Ele verifica dois workers concorrentes,
barreiras, notificacoes, fila, referencias e resultados apos join.

### Ganho medido

O [compare.py](../../scripts/benchmarks/threads/compare.py) compara o código gerado antes e depois do reaproveitamento de workers, das esperas que dormem e das melhorias na geração de código. Cada valor é a mediana antiga dividida pela nova, em nove amostras. Esses microbenchmarks isolam operações, então programas inteiros ganham menos. Criar texto a cada chamada quase não mudou. No Windows os compiladores eram builds de desenvolvimento, o que pesa principalmente na linha de `@task` hospedado.

| Carga | Linux (WSL2) | Windows |
| --- | ---: | ---: |
| 2.000 spawn e join em sequência | 523× | 411× |
| 400 lotes de quatro workers curtos | 50,5× | 76,3× |
| Mutex sem disputa | 36,3× | 4,68× |
| Mutex disputado por quatro threads | 19,5× | 2,36× |
| Clone e leitura de Arc com leitura de RwLock | 23,3× | 4,99× |
| Ida e volta em canais | 9,23× | 3,53× |
| Alternância com condvar | 14,2× | 6,20× |
| Barreira com quatro threads | 3,01× | 2,52× |
| 3.000 jobs hospedados de `@task` | 2,90× | 4,45× |
| Chamadas recursivas | 2,28× | 2,27× |
| Laço de inteiros | 2,97× | 2,98× |
| push em vetor | 2,11× | 1,72× |
| Leitura e escrita em vetor | 1,47× | 1,46× |
| Laço de inteiros em programa que cria texto | 1,59× | 1,84× |
| Texto criado a cada chamada | 1,09× | 1,00× |

Dados brutos: [Linux](../benchmarks/native-threads-linux-2026-12-30.json), [repetição no Linux](../benchmarks/native-threads-linux-repeat-2026-12-30.json), [Windows](../benchmarks/native-threads-windows-2026-12-30.json) e [repetição no Windows](../benchmarks/native-threads-windows-repeat-2026-12-30.json).

## Guardas RAII e Arc tipado

O AOT direto tambem aceita os imports mutex_guard, rwlock_read_guard,
rwlock_write_guard, Arc e spawn_arc. O construtor do guard deve inicializar
uma variavel local. O compilador libera o lock automaticamente ao sair do
escopo, inclusive retorno antecipado, saida de loop e propagacao de Result.
Guardas nao podem ser copiados, emprestados ou enviados a outras funcoes ou
threads. drop(guard) no escopo de declaracao permite liberar antes.
Guardas Mutex e RwLock de escrita oferecem get() e set(int); o de leitura
apenas get(). wait(cond_slot) no guard Mutex libera e readquire o lock;
reavalie a condicao em loop. O unlock manual nao libera uma guarda RAII.

Arc<int>, Arc<bool>, Arc<string>, Arc<Vec<int>> e Arc<Vec<bool>> possuem
valores imutaveis em um banco
separado, com contagem de referencias e 64 slots de alocacao. Declare o tipo
explicitamente e inicialize via Arc::new(value). clone() deve inicializar
uma nova variavel local; cada dono libera sua referencia automaticamente.
get() le o valor. Textos permanecem na arena imutavel ate o fim do processo,
mas o slot do Arc e reutilizado apos a ultima referencia forte. Vetores
consomem o dono original verificado (inutilizavel ate reinicializacao),
expoem somente len(), get(index) e indexacao, e liberam a alocacao nativa
real apos a ultima referencia forte. Nenhum vetor mutavel ou emprestado
pode escapar do registro Arc.

spawn_arc(owner, worker) conserva o dono do pai e transfere uma referencia
adicional para uma funcao nomeada com um parametro Arc<T> do mesmo tipo e
retorno int. A thread libera essa referencia ao sair normalmente.
Ainda nao se aceitam payload arbitrario, Mutex<T> mutavel generico,
Weak<T> tipado, transferencias de closures, traits genericos nem
poisoning/desenrolamento por panic.

[Exemplo nativo de guardas e donos](../../examples/native/sync-owners.mika).

## Um programa para os quatro backends

Use funções nomeadas de `@atomic` e `@sync`. Cada execução cria um banco próprio. Os workers da mesma execução compartilham as células. Aguarde cada worker com `join` antes de ler o resultado final. Os tipos genéricos da biblioteca Rust têm uma API separada.

[atomic_extended.mika](https://github.com/liy77/mikasa/blob/main/examples/native/atomic_extended.mika) · [sync-owners.mika](https://github.com/liy77/mikasa/blob/main/examples/native/sync-owners.mika)

Para distribuir o exemplo com verificação de ownership, compile o pacote de fontes com `--owned`. A Astra verifica o pacote novamente ao executar. A saída esperada é `42` e depois `22`.

```sh
astra build --owned examples/native/thread_channel.mika -o channel.ast
astra run --owned channel.ast
```
