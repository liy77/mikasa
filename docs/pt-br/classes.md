# Classes no Mikasa

[English](../en/classes.md) · [Documentação da linguagem](README.md) · [Site](https://liy77.github.io/mikasa/docs/pt-br/classes/)

Use uma classe para reunir campos, construtor e métodos. O Mikasa gera uma `struct` e blocos `impl` no Rust. Isso não adiciona herança, despacho virtual nem coleta de lixo. Rode programas com classes pelo transpiler com Cargo. A VM dinâmica, a VM verificada, o JIT e o compilador nativo do Astra não oferecem suporte equivalente; para compartilhar código entre backends, use as declarações `struct` e funções que eles aceitam.

## Campos, construtor e métodos

```mika
class Counter {
    value: i32

    Counter(initial: i32) {
        self.value = initial
    }

    i32 get() {
        return self.value
    }

    void add(mut self, amount: i32) {
        self.value = self.value + amount
    }

    static Counter zero() {
        return Counter { value: 0 }
    }
}

func main() {
    mut counter = Counter::new(40)
    counter.add(2)
    println(counter.get())
    println(Counter::zero().get())
}
```

- O construtor dentro da classe tem o nome dela. Chame-o com `Counter::new(...)` e inicialize cada campo no construtor.
- `get()` recebe um empréstimo compartilhado por padrão. Escrever `mut self` dá a `add()` um empréstimo exclusivo: quem chama precisa declarar a variável com `mut`.
- Um método `static` não recebe `self`; chame-o pelo nome da classe, como `Counter::zero()`.
- Classes seguem as regras de ownership do Rust gerado. Um campo não copiável não passa a ser copiável por estar numa classe.

Para rodar, crie um projeto com `mikasa init`, salve o exemplo como `main.mika` e rode `mikasa run main.mika` com Cargo no PATH. A saída é `42` e depois `0`. O [exemplo completo](../../examples/mikasa/classes.mika) também está no repositório.

Para propriedades observáveis, veja o [exemplo de `willSet`/`didSet`](../../examples/mikasa/observers.mika). Para integração com código e dependências Rust, veja [a ponte Cargo](astra-cargo-bridge.md).

## Classes genéricas

Declare parâmetros de tipo simples, como `class Pair<A, B>`. O construtor infere os tipos a partir dos argumentos. O método `replace` só aceita o mesmo tipo do segundo campo, sem obrigar os campos a implementar `Copy` ou `Clone`.

```mika
class Pair<A, B> {
    first: A
    second: B

    Pair(first: A, second: B) {
        self.first = first
        self.second = second
    }

    void replace(mut self, value: B) {
        self.second = value
    }
}

func main() {
    mut pair = Pair::new(7, "before".to_string())
    pair.replace("after".to_string())
    println(pair.second)
}
```

A saída é `after`. Trocar a string por `false` é um erro de tipo. Limites de traits (como `A: Clone`), parâmetros constantes e lifetimes não são aceitos no cabeçalho de classes com construtores e métodos inline. Veja o [exemplo genérico](../../examples/mikasa/generic-class.mika).
