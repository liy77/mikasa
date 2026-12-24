# Derivações explícitas de traits (backend Rust)

[English](../en/derives.md)

Use #[derive(Trait, ...)] em struct, class ou enum para solicitar os traits
reais do Rust. Os limites dos campos são verificados pela compilação Rust.

```mika
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Key { value: int }

func main() {
    key = Key::default()
    copied = key.clone()
    println(copied.value)
}
```

```mika
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Direction {
    #[default] North,
    South,
}
```

Derives explícitos substituem os derives automáticos do transpilador; liste
todos os traits necessários. Debug permite formatação de depuração; Clone e
Copy controlam clonagem/cópia; PartialEq e Eq definem igualdade; PartialOrd e
Ord definem ordenação; Hash gera hash compatível com igualdade; Default usa
valores padrão. Em enums, marque uma variante unit com #[default].
Copy precisa de Clone; Ord precisa de PartialOrd e Eq; strings não são Copy e
floats não são Eq/Ord. Derives personalizados qualificados precisam das macros
e dependências correspondentes. Em declarações codable, Serialize e Deserialize
são acrescentados apenas quando faltam.

Astra VM, AOT direto, JIT e ownership verificado rejeitam derives explícitos.
mikasa check examina a sintaxe; a compilação Rust verifica os bounds. Structs
com invariantes não aceitam derives.
