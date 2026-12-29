# Registros e enums escalares verificados

[English](../en/astra-named-adt.md)

A VM verificada, o compilador nativo e o JIT aceitam registros não genéricos com campos int, bool, str ou outros registros concretos. Cada variante de enum não tem dados ou contém um int, bool, str ou registro verificado. Valores nomeados podem ser passados a funções, retornados, copiados para locais, lidos por campo e examinados com match. Um parâmetro `&mut` de registro é gravado de volta no chamador. A ABI é interna: cada folha do registro ocupa um slot escalar; enums usam um discriminante e slots de largura integral para os dados. Essa disposição não constitui ABI externa ou Rust portável.

```mika
struct Scene { id: int, visible: bool }
enum Event { Spawn(int), Sleep }

func int score(scene: Scene, event: Event) {
    if scene.visible {
        return match event {
            Event::Spawn(n) => scene.id + n,
            Event::Sleep => 0
        }
    }
    return 0
}

func main() {
    scene = Scene { id: 37, visible: true }
    println(score(scene, Event::Spawn(5)))
}
```

Use um braço qualificado para cada variante, com um nome novo ou `_` para todo o conteúdo. Guardas e padrões aninhados não são aceitos. Inicializadores são avaliados na ordem escrita. Ao passar um literal de registro diretamente a uma função, liste os campos na ordem da declaração; para outra ordem, atribua primeiro a uma variável local. Use funções, não instruções soltas no nível superior. As restrições são do código verificado, não do transpilador Rust completo. Valide com `astra check --owned main.mika`.

Um registro pode conter outro registro verificado, mesmo declarado depois. Leia campos por caminhos a partir de locais ou parâmetros, como `scene.bounds.near.x`. Um sub-registro pode inicializar um campo, ser atribuído a um novo local imutável ou ser passado a uma função que espera seu tipo declarado exato. Campos iguais em nome e tipo não tornam registros intercambiáveis. Literais aninhados preservam a ordem escrita; em chamadas diretas, a regra de ordem dos campos vale em cada nível. Não são aceitos ciclos, profundidades acima de 32 registros ou mais de 65 folhas escalares. Campos não podem ser enums, recursos, coleções ou referências. Veja [o exemplo de registros aninhados](../../examples/mikasa/nested-records.mika).

## Constantes, `let` e `match`

Estas formas do Rust funcionam na VM, no JIT e no AOT:

- `const NOME: T = valor`, em qualquer ordem e entre arquivos. O valor entra onde o nome é usado. Um `static` só aceita um literal. `static mut NOME: int = 0` é estado global, também dentro de módulos e ao lado de registros.
- `let x = e`, `let mut x = e`, `let (a, b) = e` e `let P = e else { return }`.
- `match` em números, booleanos, textos e tuplas escritas no próprio `match`, com `0..=9`, `10..`, `-1`, `a | b`, `nome @ 0..=9`, guardas, e `return`, `break` ou `continue` como ramo.
- Variantes de enum com vários valores ou campos nomeados: `Shape::Rect { w, .. }`. No AOT, o padrão de cada campo é um nome ou `_`, e os campos seguem as regras dos registros acima.

[Exemplo](../../examples/native/rust_forms.mika).
