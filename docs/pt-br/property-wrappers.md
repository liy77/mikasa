# Wrappers de propriedades (@propertyWrapper)

[English](../en/property-wrappers.md)

Wrappers verificados do Mikasa aplicam uma transformação inteira reutilizável a uma propriedade ou struct/classe concreta inteira. Ao contrário do antigo marcador exclusivo do Rust, a execução é real: o compilador transforma inicializações e escritas suportadas no Astra VM, VM verificada/owned, nativo AOT e Rust gerado. O valor exposto continua `int`, não um objeto wrapper gerenciado manualmente.

## Propriedades Clamped

```mika
struct Progress {
    @Clamped(0,100) percentage: int
}

func main() {
    mut progress = Progress { percentage: 180 }
    println(progress.percentage)
    progress.percentage = -20
    println(progress.percentage)
    progress.percentage += 150
    println(progress.percentage)
}
```

Imprime `100`, `0`, `100`. O built-in `@Clamped(minimum,maximum)` aceita apenas literais inteiros com sinal; o compilador rejeita limites invertidos. Valor inicial e lado direito da atribuição são avaliados uma vez; a aritmética composta ocorre antes da normalização. Leituras não executam novamente o wrapper. Leituras por `self.field` funcionam; escritas em `self` são rejeitadas porque a ABI nativa de classes ainda não preserva essas alterações.

## Declare um wrapper reutilizável e restrinja alvos

```mika
@propertyWrapper(field)
func int AddOffset(value: int, offset: int) {
    return value + offset
}

@propertyWrapper(class)
func int FloorAt(value: int, minimum: int) {
    if value < minimum { return minimum }
    return value
}

struct Person {
    @Clamped(0,120) @AddOffset(2) age: int
}

@FloorAt(0)
class Account {
    balance: int
    int current() { return self.balance }
}

func main() {
    person = Person { age: 130 }
    println(person.age)
    mut account = Account { balance: -10 }
    println(account.current())
    account.balance = 9
    println(account.current())
}
```

`@propertyWrapper(field, struct, class)` declara um ou mais alvos permitidos em função livre comum `func int Name(value: int, ...parâmetros inteiros)`. O corpo da transformação é um subconjunto puro e limitado: aritmética inteira/booleana, bindings/atribuições locais, if/else e return inteiro explícito em todos os caminhos. Chamadas, I/O, estado global, empréstimos e laços são rejeitados. Primeiro parâmetro recebe o valor proposto; até oito literais inteiros adicionais configuram o uso. Uma declaração restrita a `class` não pode anotar struct ou propriedade individual, e `field` não pode anotar tipo. Wrapper no tipo aplica a todos os campos inteiros declarados; demais tipos não mudam, e tipo sem campo inteiro é rejeitado. `@propertyWrapper(struct)` funciona do mesmo modo exclusivamente em structs.

Com vários wrappers, regras do tipo executam primeiro, seguidas das regras do campo na ordem lexical de cima para baixo/esquerda para direita. Duplicados são rejeitados, inclusive quando regra no tipo se repete no campo. No exemplo, idade resulta `122` (clamp a 120 e depois offset +2); a ordem é proposital, ponha o clamp por último se precisar limitar o resultado final. Nome desconhecido, alvo inválido, quantidade/tipo de argumentos incorretos e limites invertidos recebem diagnóstico, com sugestões para nomes parecidos. O LSP mostra nome, parâmetros e alvos permitidos.

## Escritas suportadas e limites

Inicialização usa literais explícitos `T { field: value }`. Atribuições simples, compostas (`+=`, `-=`, etc.) e incremento/decremento (`++`, `--`) sobre um receptor local mutável direto são transformados; ler a propriedade retorna valor escalar, nunca alias do armazenamento. Nomes de campos envolvidos devem ser únicos entre campos dos records no mesmo arquivo. Faça binding local antes de acessar receptor aninhado/indexado. Referências ao escalar, keypaths, acesso opcional, spread, construtores automáticos derivados/serializados, expressões raw sem transformação ou identificadores do armazenamento privado são rejeitados. Faça binding do valor antes de interpolar em uma string.

Este primeiro subconjunto portátil suporta structs/classes concretas com construção explícita de records e armazenamento `int` com sinal, não genéricos, herança, construtores de classe personalizados, getter/setter arbitrário com estado, valores projetados nem o modelo Swift completo. Não combine wrappers com acesso raw/unsafe aos campos, atributos de representação, derives, reflexão, serialização ou invariantes. Definições e acesso direto aos records envolvidos devem estar no mesmo arquivo; exponha métodos comuns a outros módulos. O identificador de armazenamento gerado é reservado na entrada do código, portanto outro arquivo Mikasa comum não pode nomeá-lo diretamente. Manipulação insegura de memória estrangeira não está isolada. Essas limitações garantem que o suporte não prometa proteção que a ABI de tipos/armazenamento atual não oferece.

Veja o exemplo executável `examples/native/property_wrappers.mika` para políticas customizadas de campos e tipos, composição, mutação e verificação real dos backends. [Tipos](types.md) e [Genéricos](mikasa-generics.md) descrevem a linguagem mais ampla.

Veja também: [Anotação de descontinuação (@deprecated)](deprecation.md).
