# Contratos e compilação do Rust gerado

Com `syntax = "rust"`, use contratos em funções escalares síncronas. Escreva expressões Rust sem efeitos colaterais nas cláusulas. O compilador verifica `requires` na entrada e `ensures` em cada retorno normal, inclusive os antecipados. `ghost` guarda um valor de entrada para o contrato. O corpo da função não pode ler essa variável.

```mikasa
func i64 step(n: i64)
    requires { n >= 0 && n <= 100 }
    ghost { before = n }
    ensures { result >= before && result <= 100 }
{
    if n == 100 { return n }
    return n + 1
}
```

O Rust gerado gera asserções Rust que continuam ativas em release. Evite trabalho caro dentro dos contratos. O otimizador pode remover verificações redundantes.

## Compilação incremental

O compilador reutiliza traduções quando a origem, a versão do compilador e a saída gerada continuam válidas. Arquivos que podem depender de caminhos externos passam pela tradução novamente. O Cargo ainda verifica as dependências.

O campo opcional `development_profile` no `properties.kson` escolhe um perfil do Cargo para builds de desenvolvimento. Releases continuam usando `profile`. Use o mesmo perfil nos dois casos se o aplicativo depender de LTO para descartar referências a bibliotecas ausentes. Com `CFORGE_CHECK=1`, o Cargo verifica os alvos sem gerar um executável.
