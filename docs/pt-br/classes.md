# Classes no Mikasa

[English](../en/classes.md) · [Documentação da linguagem](README.md) · [Site](https://liy77.github.io/mikasa/docs/pt-br/classes/)

Classes reúnem campos, construção e métodos. O subconjunto de classes concretas funciona no transpiler Rust e na VM Astra, VM verificada, JIT e AOT nativo. Classes genéricas e propriedades avançadas têm limites específicos por backend.

## Herança, interfaces e sobrescrita

```mika
interface Readable {
    int value();
}

class Base {
    count: int
    Base(initial: int) { self.count = initial }
    virtual int value() { return self.count }
    final int base_only() { return self.count + 1 }
}

class Child extends Base implements Readable {
    extra: int
    Child(initial: int, bonus: int) {
        super(initial)
        self.extra = bonus
    }
    override int value() { return super.value() + self.extra }
}

func main() {
    child = Child::new(40,2)
    println(child.value())     // 42
    println(child.base_only())  // 41
}
```

- `extends Base` herda campos, métodos e construção de uma única classe base; campos herdados não podem ser redeclarados. Uma classe pode implementar várias interfaces com `implements A, B`. Interfaces podem herdar interfaces com `extends A, B`.
- Interfaces declaram assinaturas tipadas de métodos de instância, terminadas por ponto e vírgula. Os argumentos, retorno e mutabilidade do receptor devem corresponder. Contratos ausentes, ciclos, bases desconhecidas e overrides incompatíveis são rejeitados antes da execução.
- Um método de instância herdado pode ser sobrescrito com `override` e assinatura equivalente. `virtual` indica um método sobrescrevível; métodos de instância são sobrescrevíveis por padrão. `final` impede sobrescrever o método ou estender a classe. Métodos estáticos não são sobrescritos.
- `super(...)` deve ser a primeira instrução do construtor derivado se a base tem construtor. O construtor real da base executa uma vez e seus campos são herdados. `super.method(...)` chama a implementação não mutável da base. Sem construtor derivado, um construtor comum da base é herdado. O construtor herdado verificado atualmente inicializa novos campos `int`/`bool` por padrão.
- `abstract class` pode declarar assinaturas de métodos abstratos. Descendentes concretos devem implementá-los; a classe abstrata não pode ser instanciada diretamente.

O verificador compartilhado resolve e reduz a hierarquia antes da execução, usando o override do receptor concreto no transpiler Rust, VM, VM verificada, JIT e AOT PE/ELF independente. São **classes por valor**, com despacho estático pelo tipo concreto, não upcasting implícito, trait objects com despacho em runtime ou coleta de lixo. Declarações de herança e interfaces precisam estar no mesmo arquivo; herança genérica, chamadas mutáveis via `super.method` e armazenamento genérico de objetos de interface ainda não estão implementados. O AOT utiliza os layouts de registro/retorno já suportados.

Execute o [exemplo completo](../../examples/mikasa/inheritance.mika) com `mikasa run --backend rust`, `astra run`, `astra run --owned`, `astra jit` ou compile com `astra native` e execute o binário.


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

Para rodar, crie um projeto com `mikasa init`, salve o exemplo como `main.mika` e rode `mikasa run --backend rust main.mika` com Cargo no PATH. A saída é `42` e depois `0`. O [exemplo completo](../../examples/mikasa/classes.mika) também está no repositório.

Para propriedades observáveis, veja o [exemplo de `will_set`/`did_set`](../../examples/mikasa/observers.mika). Para integração com código e dependências Rust, veja [a ponte Cargo](astra-cargo-bridge.md).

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
