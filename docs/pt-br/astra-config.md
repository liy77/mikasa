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
Os diagnósticos do editor usam, por padrão, o alvo da máquina local e o
backend `rust`. Para visualizar outro alvo, o cliente LSP pode enviar este
objeto em `initialize.initializationOptions` (reinicie o servidor após alterar):

```json
{"mikasaTarget":{"os":"windows","arch":"x86_64","backend":"native"}}
```

No VS Code, configure `mikasa.diagnosticTarget` com o objeto interno e recarregue a janela.

O servidor usa o alvo informado nos diagnósticos condicionais, inclusive
na análise de macros/comptime; isso **não** altera o alvo de compilação
nem a implantação. Exportações específicas de sistema de `@system`
mostram o SO suportado no autocomplete e no hover; o autocomplete também
informa se o SO selecionado suporta a exportação. O editor avisa sobre
chamadas diretas a funções importadas por nome (inclusive com alias) que não
são suportadas no alvo. O import em si é permitido. Itens desativados por
`#[config]` não geram o aviso. Chamadas reais continuam retornando
Unsupported (-11) quando o serviço não é suportado nesse SO.

No Astra, o editor reconhece o teste direto `if system_abi_id() == 1` (ou
`!=`), incluindo alias importado, para suprimir avisos em ramos sabidamente
inativos no SO selecionado. Também reconhece chamadas diretas às consultas
`System::is_windows()`, `is_macos()`, `is_ios()`, `is_android()`, `is_linux()` e
`Win32::supported()` (ou equivalentes das classes de plataforma), incluindo
negação e alias. Métodos estáticos fora do SO suportado geram aviso de -11
ou retorno de texto vazio, conforme a API real. Os IDs são Windows=1, macOS=2, iOS=3, Android=4,
Linux=5. Isso não é uma análise geral de fluxo, nem prova de segurança, nem
garantia de backend disponível. Para seleção em tempo de compilação use
`#[config(target_os = "windows")]` no import e na declaração que o utiliza.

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
