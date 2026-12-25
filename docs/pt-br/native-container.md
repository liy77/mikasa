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

## Planos tipados para contêineres Linux

`@containers` é um alias de `@container`. A classe `ContainerPlan` constrói argumentos validados e reutilizáveis para contêineres Linux, inclusive os servidos pelo Docker Desktop. Criar e inspecionar um plano **não** executa o motor. A API AOT depende dos serviços nativos; não é um motor OCI autônomo.

```mika
import { ContainerPlan } from @containers
func main() {
    plan = ContainerPlan::linux("mikasa-scratch:local", "demo")
    plan.memoryMiB(64)
    plan.cpuMilli(250)
    plan.pidsLimit(32)
    plan.tmpMiB(0)
    plan.autoRemove(true)
    if plan.status() == 0 {
        count = plan.argCount()
        for i in 0..count { println(plan.argAt(i)) }
    }
    _closed = plan.close()
}
```

Padrões: rede desativada; sem download automático de imagem; raiz somente leitura; todas as capabilities Linux removidas; no-new-privileges; UID/GID 65532; 256 MiB de memória e limite memória+swap igual (sem solicitar swap adicional); uma CPU; 128 processos; tmpfs em /tmp de 16 MiB (nosuid/noexec/nodev). Nenhum volume do host ou credencial é adicionado. O motor precisa suportar os argumentos e controles. Verifique o código de saída: ambientes rootless, cgroups incompatíveis, daemon remoto ou imagem incompatível podem recusar o plano. A API não confirma a aplicação do isolamento pelo sistema operacional.

| Método ContainerPlan | Efeito |
| --- | --- |
| linux(image, name) / fromJson(text) | Cria plano com identificadores explícitos ou JSON validado |
| status() / close() | 0 pronto, negativo em erro; libera handle compartilhado |
| memoryMiB(n) / cpuMilli(n) / pidsLimit(n) | 16–1.048.576 MiB; 100–64.000 milésimos de CPU; 16–4.096 PIDs |
| tmpMiB(n) | 0 desativa o tmpfs; caso contrário, 1–4.096 MiB, até o limite de memória |
| user(uid, gid) | UID e GID numéricos não zero, cada um até 2.147.483.647 |
| network(name) | none por padrão; escolha bridge ou rede nomeada; host/container recusados |
| pullPolicy(policy) | never (padrão), missing, always |
| detached(bool) / autoRemove(bool) | Desativados por padrão; execução em segundo plano ou remoção ao encerrar |
| env(key, value) | Adiciona/substitui variável de ambiente explícita |
| bindReadOnly(host, target) / bindReadWrite(host, target) | Caminho absoluto explícito no host e no contêiner |
| volumeReadOnly(name, target) / volumeReadWrite(name, target) | Volume nomeado explícito; o motor pode criá-lo |
| commandArg(value) | Acrescenta um argumento depois da imagem |
| argCount() / argAt(index) | Prévia dos argumentos exatos do motor, iniciando por run, sem executável |
| command(executable) | Cria ContainerCommand separado, sem executar |
| run(executable, timeoutMs) | Executa explicitamente no motor escolhido e retorna ContainerResult |

Alterações retornam 0 ou erro negativo; um plano inválido permanece inválido. Limites: 64 KiB de JSON/manifesto de argumentos, até 128 variáveis de ambiente e 128 argumentos (4 KiB por valor), 32 montagens; o Astra também limita os recursos compartilhados vivos. Caminhos de montagem devem ser absolutos e limpos, com barras normais, sem vírgula, igual, aspas ou caracteres de controle. Montagens sobrepostas, sockets diretos e caminhos sensíveis comuns como /proc, /sys, /dev e /run são recusados. São verificações sintáticas, não validação de segurança do sistema de arquivos ou namespace. Montagens explícitas podem expor dados por aliases, links simbólicos ou diretórios superiores; só código confiável deve escolhê-las. A prévia contém valores de ambiente; não registre segredos.

### Configuração declarativa

Passe uma string JSON (por exemplo, leitura de arquivo limitada via @fs) para `ContainerPlan::fromJson`. Carregar o JSON não executa nada automaticamente. Campos desconhecidos e valores inválidos são recusados, não ignorados.

```json
{
  "image": "mikasa-scratch:local",
  "name": "demo",
  "memory_mib": 64,
  "cpu_milli": 250,
  "pids": 32,
  "tmp_mib": 0,
  "auto_remove": true,
  "network": "none",
  "pull": "never",
  "env": {"MODE": "demo"},
  "args": []
}
```

Só image e name são obrigatórios. Também são aceitas as chaves uid, gid, detached e mounts. Cada montagem é um objeto com kind ("bind" ou "volume"), source, target e read_only (booleano). Montagem gravável, rede nomeada ou outra política de download exigem escolha explícita. O código de saída e diagnóstico do motor determinam o sucesso; carregar o plano não verifica existência de imagem, rede ou volume.

### Ciclo de vida e observação finita

Use ContainerEngine::open(executable) com o caminho absoluto de um CLI confiável. Os métodos start, stop, inspect e remove continuam disponíveis. Os novos métodos `logsTail(name, lines, timeoutMs)` (0–10.000 linhas), `stats(name, timeoutMs)` (uma amostra, sem streaming), `restart(name, timeoutMs)` e `wait(name, timeoutMs)` complementam a API. Pare/remova um contêiner explicitamente quando necessário; fechar handles só libera recursos do Mikasa. O timeout do cliente não encerra um contêiner que roda independentemente.

### Imagem scratch minúscula

Veja o [exemplo container-scratch](https://github.com/liy77/mikasa/tree/main/examples/native/container-scratch) no repositório: executável AOT autônomo Linux x86-64, sem sistema operacional base ou broker de serviços, e layout OCI reproduzível criado com um empacotador que usa apenas a biblioteca padrão Python. O exemplo verificado gerou **618 B de executável**, **475 B de camada compactada** e **1.529 B (1,49 KiB) de conteúdo total dos arquivos OCI**. Dois layouts ficaram idênticos byte a byte; o ELF rodou diretamente no Linux. Os tamanhos são desse exemplo mínimo, não uma garantia geral; não foi usado daemon Docker/Podman para testar a execução da imagem OCI. Outros alvos nativos ou programas que precisem de serviços Astra/bibliotecas compartilhadas não são suportados por esse empacotador scratch.
