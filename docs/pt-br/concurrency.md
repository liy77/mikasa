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

Astra VM, AOT direto, JIT e ownership verificado rejeitam esses módulos
explicitamente. Não há promessa de ausência de deadlocks nem de suporte
do verificador de capacidades para efeitos opacos. Um arquivo local pode ser
importado por caminho explícito; os nomes simples atomic e sync são reservados.

[Exemplo completo](../../examples/mikasa/atomic-sync.mika).
