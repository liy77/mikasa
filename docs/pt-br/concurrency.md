# Bibliotecas atomic e sync

[English](../en/concurrency.md)

Os módulos são implementados com primitivas reais do Rust e estão disponíveis
no backend que transpila para Rust. Não são simulados na VM.

- atomic: AtomicInt (AtomicI64, equivalente ao int), AtomicUInt, AtomicBool,
  tipos atômicos com diferentes larguras, Ordering, fence e compiler_fence.
- sync: Arc, Weak, Mutex, RwLock, guardas RAII, Barrier, Condvar, Once,
  OnceLock, canais, threads, JoinHandle e spawn_with.

As operações new, load, store, swap, fetch_add, fetch_sub e compare_exchange
respeitam as ordenações Relaxed, Acquire, Release, AcqRel e SeqCst. Use a
ordenação permitida pela operação; combinações inválidas podem causar panic.
A adição/subtração atômica tem comportamento de wrap como no Rust.

```mikasa
import { AtomicInt, Ordering } from atomic
import { Arc, spawn_with } from sync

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
JIT e ownership verificado; o AOT direto oferece o banco atômico a seguir. Não há promessa de ausência de deadlocks nem de suporte
do verificador de capacidades para efeitos opacos. Um arquivo local pode ser
importado por caminho explícito; os nomes simples atomic e sync são reservados.

[Exemplo completo](../../examples/mikasa/atomic-sync.mika).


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
A ordenação é SeqCst: instruções XCHG, LOCK XADD, LOCK CMPXCHG ou MFENCE,
e leitura alinhada com barreira.

```mikasa
import { atomic_load, atomic_store, atomic_fetch_add } from atomic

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
O banco é compartilhado entre funções do mesmo processo, não entre processos;
não cria threads e não expõe ponteiros. Os tipos Rust AtomicInt, Arc, Mutex,
RwLock e canais continuam disponíveis apenas na rota Rust. A VM, JIT,
ownership verificado e locks de fonte não aceitam esse banco nesta etapa.
As operações são consideradas efeitos; não são aceitas como puras.

[Exemplo nativo](../../examples/native/atomic_bank.mika).
