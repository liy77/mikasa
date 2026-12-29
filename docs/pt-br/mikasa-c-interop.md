# Chame funções Mikasa de C ou C++

[English](../en/mikasa-c-interop.md)

`mikasa c-lib` empacota funções de um arquivo Mikasa como uma biblioteca
estática para a máquina atual. Isso permite migrar um módulo por vez sem
reescrever o programa que já chama essas funções.

```sh
mikasa c-lib examples/mikasa/c-lib/counter.mika --export triangular,even

cc -std=c11 -I dist/c/counter examples/mikasa/c-lib/client.c \
  dist/c/counter/libcounter.a $(cat dist/c/counter/counter.link.txt) \
  -o dist/c/counter/client

./dist/c/counter/client
# 8 -> 36 (even)
```

Os artefatos são `counter.h`, `libcounter.a` (ou `counter.lib` com MSVC)
e `counter.link.txt`. O último contém as bibliotecas de sistema que o
`rustc` solicita para o linker, na ordem indicada. O cabeçalho já declara
`extern "C"` para uso em C++. Em Windows, use um linker da mesma
toolchain e arquitetura usadas pelo `rustc`.

Os símbolos seguem o formato `mika_<biblioteca>_<funcao>`. O nome da
biblioteca vem do arquivo por padrão; use `--name` para fixar um nome
diferente. Evite o mesmo prefixo em bibliotecas que serão ligadas juntas.
Use `-o DIR` para escolher a pasta de saída. Sem ele, a saída usa
`build.output_dir` de `mikasa.toml` (ou `dist`) com o sufixo
`c/<biblioteca>`. Sem `FILE`, usa a entrada configurada ou `main.mika`.

## Limites da interface

- Exporte funções de nível superior, com tipos explícitos nos
  parâmetros e um contrato [`#[needs(...)]`](blood-inspiracao.md).
  O compilador verifica também o código que elas chamam; um import
  ou uma chamada opaca não recebe permissão implícita.
- Os parâmetros e os resultados aceitam inteiros de 8, 16, 32 e 64 bits
  com ou sem sinal, `f32`, `f64` e `bool`. Os aliases Mikasa também
  funcionam, como `int` (`int64_t`) e `float` (`double`). Uma função
  sem resultado vira `void`. Na fronteira, `bool` usa `uint8_t`: uma
  entrada diferente de zero representa verdadeiro; a saída é 0 ou 1.
- Strings, ponteiros, referências, coleções, genéricos e tipos com
  layout variável não são aceitos pela ABI. A biblioteca é feita a
  partir de um arquivo de funções Mikasa sem imports. Não há chamadas
  de Mikasa para C nesse comando; para carregar e chamar bibliotecas C, consulte [@c](native-c-ffi.md).
- O código das funções é transpilado para Rust e compilado com
  `rustc`, **sem Cargo nem rustfmt**. A implementação é compilada com
  `forbid(unsafe_code)`. A única exceção gerada é o atributo que
  fixa o nome de cada símbolo C. As checagens de overflow inteiro ficam
  ligadas. Um panic encerra o processo em vez de atravessar a
  fronteira C. Não é um mecanismo de recuperação de erros nem uma
  sandbox para código não confiável.

O comando usa o alvo da máquina e não é o backend AOT do Mikasa.
