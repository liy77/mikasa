# Configuração condicional no Mikasa

[English](../en/astra-config.md)

Use `#[config(...)]` para escolher imports e itens de nível superior antes de
resolver as bibliotecas. A condição vale para **o próximo item**, não para
o arquivo inteiro. Duas condições empilhadas precisam ser verdadeiras.

```mika
#[config(target_os = "windows")]
import { open_data } from windows_impl

#[config(unix)]
import { open_data } from unix_impl

#[config(backend = "vm")]
import { fd } from @fd
```

Isso não instala bibliotecas e não abre uma DLL ou `.so` diretamente. Permite
escolher entre módulos Mikasa, bibliotecas que o backend já oferece e as
formas de interoperabilidade que ele já suporta. Um caminho inativo não é
procurado. Um import ativo obedece às mesmas regras de resolução de sempre.

| Condição | Seleciona |
| --- | --- |
| `target_os = "windows"`, `target_os = "linux"` | Sistema operacional alvo. |
| `target_arch = "x86_64"` | Arquitetura alvo. |
| `target_family = "unix"`, `windows`, `unix` | Família alvo. Os atalhos equivalem a testar a família. |
| `backend = "vm"`, `backend = "native"`, `backend = "rust"` | VM do Astra, backend de máquina do Astra ou transpiler do Mikasa. |
| `all(...)`, `any(...)`, `not(...)` | E, ou, negação. `not` recebe exatamente uma condição. |

A VM usa a plataforma que está rodando o Astra. No `astra build`
de bytecode, a seleção é gravada no conteúdo do `.ast`; mover esse arquivo
para outro sistema não reavalia as condições. Em `astra build --native`,
a seleção segue `--target` (ou o alvo padrão do host). Um cruzamento
Linux → Windows seleciona a implementação Windows durante o build.
O transpiler `mikasa build --backend rust` usa o alvo efetivo do build Rust, incluindo
`--target`. Para dependências com configuração Cargo personalizada que
não aponta para um único alvo, especifique um alvo suportado explicitamente.
Os diagnósticos do editor usam o alvo da máquina local e o backend `rust`.

```sh
astra run examples/mikasa/config/main.mika
astra build --native --target linux-x86_64 examples/mikasa/config/main.mika -o config-linux
astra build --native --target windows-x86_64 examples/mikasa/config/main.mika -o config.exe
```

Para usar import de uma biblioteca de sistema já exposta na VM, por exemplo:

```mika
#[config(backend = "vm")]
import { fd } from @fd

#[config(backend = "vm")]
func main() {
    println(fd(".", ".mika"))
}

#[config(not(backend = "vm"))]
func main() {
    println("busca de arquivos disponível no modo VM")
}
```

As anotações são para itens de nível superior (por exemplo, imports,
funções e declarações de tipos), não para instruções dentro de funções
nem para declarar ou baixar dependências do sistema. Uma condição inválida
produz erro no fonte; o código selecionado continua sujeito aos limites
e à checagem do backend.

## Verificação e medição

```sh
cargo test --locked -p mikasa-syntax -p astra-vm -p mikasa-lsp
cargo test --locked -p mikasa --test transpiler_config
cargo run --release --locked -p astra-vm --example native_owned_bench
```

Sem marcador de configuração, a etapa de seleção devolve o texto original
por referência, sem copiar ou tokenizar. O backend nativo recebe a AST da
linha de comando por valor, sem cloná-la. O microbenchmark compara as duas
interfaces com uma AST de 700 funções já analisadas; ele não mede a
inicialização do CLI, leitura de disco, parsing, nem o tempo de execução
do programa gerado.
