# Contêineres Docker / Podman (@container)

[English](../en/native-container.md)

Use Docker ou Podman no Mikasa com as mesmas classes na VM Astra, no JIT opcional, no AOT nativo com serviços e no transpiler Rust. A biblioteca executa o CLI do motor escolhido explicitamente e passa cada argumento separadamente. **Não** implementa isolamento OCI, não instala o motor, não inicia o daemon e não utiliza shell. É necessário instalar o Docker ou Podman, ter as permissões adequadas e, para operações no daemon, mantê-lo em execução.

## Consultar versão e contêineres

No Windows, escolha o executável real docker.exe ou podman.exe (não um arquivo batch); no Linux/macOS, docker ou podman. Um caminho absoluto permite escolher exatamente o binário a executar. No AOT com serviços, o CLI é executado pelo host do serviço, não dentro do namespace do executável gerado.

```mika
import { ContainerEngine, ContainerResult } from @container

func main() {
    engine = ContainerEngine::open("docker")
    version = engine.version(5000)
    if version.valid() && version.status() == 0 {
        if version.stdoutLen() <= 65536 {
            println(version.stdoutText())
        }
    }
    version.close()
    listed = engine.allContainers(10000)
    println(listed.status())
    if listed.valid() && listed.stdoutLen() <= 65536 {
        println(listed.stdoutText())
    }
    listed.close()
    engine.close()
}
```

No Windows, troque o primeiro argumento por "docker.exe". version() é uma consulta somente leitura; allContainers() consulta o motor já em execução sem criar ou alterar contêineres. Use a mesma fonte em todos os backends. Se o daemon estiver desligado, o processo pode ser válido, mas terminar com código diferente de zero e diagnóstico em stderr.

## Argumentos explícitos, sem shell

Use command() e arg() para opções além dos métodos de conveniência. Cada arg() é um único argumento, inclusive espaços e caracteres especiais. NUL ou manifesto acima de 64 KiB invalida o comando e impede sua execução.

```mika
import { ContainerEngine } from @container

func main() {
    engine = ContainerEngine::open("docker")
    command = engine.command("ps")
    command.arg("--all")
    command.arg("--format")
    command.arg("{{.ID}} {{.Names}}")
    result = command.run(10000)
    println(result.status())
    result.close()
    command.close()
    engine.close()
}
```

Comparação direta com Rust usando o mesmo argv (sem as funções de timeout e captura limitada do wrapper Mikasa):

```rust
use std::process::Command;
let output = Command::new("docker")
    .args(["ps", "--all", "--format", "{{.ID}} {{.Names}}"])
    .output()?;
println!("{:?}", output.status.code());
```

## API

| Método ContainerEngine | Efeito |
| --- | --- |
| ContainerEngine::open(executable: &str) | Cria descritor reutilizável, sem iniciar o motor |
| valid() / close() | Validade e liberação do descritor |
| version(timeoutMs) | Versão do cliente |
| info(timeoutMs) | Informações do motor |
| containers(timeoutMs) / allContainers(timeoutMs) | Contêineres rodando / todos |
| images(timeoutMs) | Lista de imagens |
| inspect(name, timeoutMs) / logs(name, timeoutMs) | Inspeção ou logs finitos |
| start(name, timeoutMs) / stop(name, timeoutMs) | Alteração de estado |
| remove(name, timeoutMs) | Remove contêiner, sem remoção forçada |
| pull(image, timeoutMs) | Download de imagem |
| runDetached(image, name, timeoutMs) | Roda contêiner nomeado em segundo plano |
| command(verb) | Constrói um subcomando arbitrário do CLI |

| Método ContainerCommand | Significado |
| --- | --- |
| arg(value: &str) | Acrescenta um argumento; 0 em sucesso, negativo em erro |
| status() | 0 pronto ou erro negativo (argumento inválido impede execução) |
| run(timeoutMs) | Executa sincronamente e retorna ContainerResult |
| close() | Libera o construtor; não encerra contêineres |

| Método ContainerResult | Significado |
| --- | --- |
| valid() | Processo terminou e sua saída pode ser lida; não significa código 0 |
| status() | Código real de saída ou erro negativo do serviço |
| stdoutLen() / stderrLen() | Número de bytes capturados ou estado negativo |
| stdoutChunk(offset, count) / stderrChunk(offset, count) | Vec<int> binário com até 65.536 bytes a partir de um deslocamento |
| stdoutText() / stderrText() | Texto UTF-8 estrito até 65.536 bytes, ou string vazia em erro; use os blocos para dados binários |
| close() | Libera o resultado; cópias referenciam o mesmo recurso |

Leia o resultado em vários blocos. Reúna os bytes antes de decodificar texto se uma sequência UTF-8 atravessar a fronteira entre blocos. Blocos vazios também representam faixa inválida ou handle encerrado; confira valid() e o tamanho. O timeout varia de 1 a 60.000 ms. Cada processo captura até 8 MiB somando stdout e stderr; no Astra valem também os limites dos recursos compartilhados e do banco de bytes. Estados negativos incluem -1 inválido, -2 executável ausente, -3 permissão negada, -7 encerrado, -8 timeout e -9 limite.

**Importante:** operações iniciadas no daemon podem continuar após o timeout do cliente, pois o motor é independente. A biblioteca não é um sandbox; código confiável escolhe motor e argumentos, e as permissões normais do motor se aplicam. Não forneça opções não confiáveis ao motor. Somente comandos escolhidos explicitamente são executados. A API atual é finita e não interativa (stdin fechado, sem TTY ou streaming attach).

[Serviço de processo e I/O](native_services_io.md)

