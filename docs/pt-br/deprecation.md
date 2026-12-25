# Anotação de descontinuação (@deprecated)

[English](../en/deprecation.md)

Marque uma API existente como não recomendada sem removê-la nem alterar sua execução. Use `@deprecated`, `@deprecated()` ou `@deprecated("mensagem de substituição")`. A mensagem é opcional; quando presente deve ser uma string literal de uma linha, até 4.096 bytes, não uma expressão de execução.

```mika
@deprecated("Use b instead")
func int a() {
    return 1
}

func int b() {
    return 2
}

class Test {
    @deprecated("Use new prop instead")
    old: int;
    new_value: int;
}

func main() {
    println(a())
    t = Test { old: 1, new_value: 2 }
    println(t.old)
    println(b())
}
```

O compilador avisa na referência real, não só por encontrar a declaração. O exemplo continua rodando. Inicializar um campo também é usar esse campo. Os avisos vão para stderr ao compilar ou executar o código-fonte; a saída normal permanece em stdout. `mikasa check` inclui esses avisos no relatório; o modo explícito `--deny-warnings` pode recusar avisos. A anotação não altera visibilidade, permissões, layout do objeto nem disponibilidade da API antiga.

As formas de declaração da sintaxe comum do Mikasa incluem funções livres, classes, structs, traits, aliases de tipo, enum e variantes, campos/métodos/construtores de classes, métodos de impl, importações nomeadas explícitas e bindings locais/globais e parâmetros interpretados pelo AST. Os metadados ficam no código-fonte; AOT nativo, VM, JIT e emissor Rust consomem o mesmo código mascarado, preservando os bytes.

Para APIs públicas em outro arquivo local, importe o símbolo explicitamente:

```mika
// helpers.mika
@deprecated("Use next instead")
pub func int previous() { return 1 }

pub func int next() { return 2 }
```

```mika
// main.mika
import { previous as legacy, next } from helpers
func main() {
    println(legacy())
    println(next())
}
```

O aviso em `legacy()` carrega a mensagem do arquivo importado. Um binding local com o mesmo nome de um global descontinuado não é aquela declaração. Um campo homônimo de outra classe não é aquele campo. O servidor de linguagem marca referências resolvidas com aviso e tag de descontinuação, mostra a explicação no hover e marca sugestões nomeadas e de membros quando o tipo é conhecido.

É um aviso, não outro verificador de tipos: expressões ambíguas, tipos dinâmicos de receptor, declarações não suportadas pelo backend, símbolos externos Rust/C e fontes ausentes em artefatos reproduzidos não têm diagnóstico garantido. Um alvo inválido ou argumento malformado falha na validação sintática, em vez de afirmar suporte inexistente. Captura/reprodução de fontes congeladas, source locks, builds vigiados e modo guarded não reabrem imports do ambiente para esses avisos. Diagnósticos de fontes vivas inspecionam até 64 imports explícitos, 2 MiB por arquivo regular e 8 MiB no total. Executáveis nativos compilados não repetem a análise de código-fonte durante a execução.
