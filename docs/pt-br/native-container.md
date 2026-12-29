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
        if version.stdout_len() <= 65536 {
            println(version.stdout_text())
        }
    }
    version.close()
    listed = engine.all_containers(10000)
    println(listed.status())
    if listed.valid() && listed.stdout_len() <= 65536 {
        println(listed.stdout_text())
    }
    listed.close()
    engine.close()
}
```

No Windows, troque o primeiro argumento por "docker.exe". version() é uma consulta somente leitura; all_containers() consulta o motor já em execução sem criar ou alterar contêineres. Use a mesma fonte em todos os backends. Se o daemon estiver desligado, o processo pode ser válido, mas terminar com código diferente de zero e diagnóstico em stderr.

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
| version(timeout_ms) | Versão do cliente |
| info(timeout_ms) | Informações do motor |
| containers(timeout_ms) / all_containers(timeout_ms) | Contêineres rodando / todos |
| images(timeout_ms) | Lista de imagens |
| inspect(name, timeout_ms) / logs(name, timeout_ms) | Inspeção ou logs finitos |
| start(name, timeout_ms) / stop(name, timeout_ms) | Alteração de estado |
| remove(name, timeout_ms) | Remove contêiner, sem remoção forçada |
| pull(image, timeout_ms) | Download de imagem |
| run_detached(image, name, timeout_ms) | Roda contêiner nomeado em segundo plano |
| command(verb) | Constrói um subcomando arbitrário do CLI |

| Método ContainerCommand | Significado |
| --- | --- |
| arg(value: &str) | Acrescenta um argumento; 0 em sucesso, negativo em erro |
| status() | 0 pronto ou erro negativo (argumento inválido impede execução) |
| run(timeout_ms) | Executa sincronamente e retorna ContainerResult |
| close() | Libera o construtor; não encerra contêineres |

| Método ContainerResult | Significado |
| --- | --- |
| valid() | Processo terminou e sua saída pode ser lida; não significa código 0 |
| status() | Código real de saída ou erro negativo do serviço |
| stdout_len() / stderr_len() | Número de bytes capturados ou estado negativo |
| stdout_chunk(offset, count) / stderr_chunk(offset, count) | Vec<int> binário com até 65.536 bytes a partir de um deslocamento |
| stdout_text() / stderr_text() | Texto UTF-8 estrito até 65.536 bytes, ou string vazia em erro; use os blocos para dados binários |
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
    plan.memory_mib(64)
    plan.cpu_milli(250)
    plan.pids_limit(32)
    plan.tmp_mib(0)
    plan.auto_remove(true)
    if plan.status() == 0 {
        count = plan.arg_count()
        for i in 0..count { println(plan.arg_at(i)) }
    }
    _closed = plan.close()
}
```

Padrões: rede desativada; sem download automático de imagem; raiz somente leitura; todas as capabilities Linux removidas; no-new-privileges; UID/GID 65532; 256 MiB de memória e limite memória+swap igual (sem solicitar swap adicional); uma CPU; 128 processos; tmpfs em /tmp de 16 MiB (nosuid/noexec/nodev). Nenhum volume do host ou credencial é adicionado. O motor precisa suportar os argumentos e controles. Verifique o código de saída: ambientes rootless, cgroups incompatíveis, daemon remoto ou imagem incompatível podem recusar o plano. A API não confirma a aplicação do isolamento pelo sistema operacional.

| Método ContainerPlan | Efeito |
| --- | --- |
| linux(image, name) / from_json(text) | Cria plano com identificadores explícitos ou JSON validado |
| status() / close() | 0 pronto, negativo em erro; libera handle compartilhado |
| memory_mib(n) / cpu_milli(n) / pids_limit(n) | 16–1.048.576 MiB; 100–64.000 milésimos de CPU; 16–4.096 PIDs |
| tmp_mib(n) | 0 desativa o tmpfs; caso contrário, 1–4.096 MiB, até o limite de memória |
| user(uid, gid) | UID e GID numéricos não zero, cada um até 2.147.483.647 |
| network(name) | none por padrão; escolha bridge ou rede nomeada; host/container recusados |
| pull_policy(policy) | never (padrão), missing, always |
| detached(bool) / auto_remove(bool) | Desativados por padrão; execução em segundo plano ou remoção ao encerrar |
| publish_loopback(host, container) | Publica uma porta TCP apenas em 127.0.0.1 no host; 1–65.535, até 16 portas, exige rede diferente de none |
| exec_tmp_mib(n) | Desativado por padrão; adiciona um tmpfs executável privado em /var/tmp/exec (modo 0700, do usuário do contêiner) para runtimes que emitem código ao iniciar |
| restart_policy(policy) | no, always, unless-stopped ou on-failure; não combina com auto_remove |
| env(key, value) | Adiciona/substitui variável de ambiente explícita |
| bind_read_only(host, target) / bind_read_write(host, target) | Caminho absoluto explícito no host e no contêiner |
| volume_read_only(name, target) / volume_read_write(name, target) | Volume nomeado explícito; o motor pode criá-lo |
| command_arg(value) | Acrescenta um argumento depois da imagem |
| arg_count() / arg_at(index) | Prévia dos argumentos exatos do motor, iniciando por run, sem executável |
| command(executable) | Cria ContainerCommand separado, sem executar |
| run(executable, timeout_ms) | Executa explicitamente no motor escolhido e retorna ContainerResult |

Alterações retornam 0 ou erro negativo; um plano inválido permanece inválido. Limites: 64 KiB de JSON/manifesto de argumentos, até 128 variáveis de ambiente e 128 argumentos (4 KiB por valor), 32 montagens; o Astra também limita os recursos compartilhados vivos. Caminhos de montagem devem ser absolutos e limpos, com barras normais, sem vírgula, igual, aspas ou caracteres de controle. Montagens sobrepostas, sockets diretos e caminhos sensíveis comuns como /proc, /sys, /dev e /run são recusados. São verificações sintáticas, não validação de segurança do sistema de arquivos ou namespace. Montagens explícitas podem expor dados por aliases, links simbólicos ou diretórios superiores; só código confiável deve escolhê-las. A prévia contém valores de ambiente; não registre segredos.

### Configuração declarativa

Passe uma string JSON (por exemplo, leitura de arquivo limitada via @fs) para `ContainerPlan::from_json`. Carregar o JSON não executa nada automaticamente. Campos desconhecidos e valores inválidos são recusados, não ignorados.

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

Só image e name são obrigatórios. Também são aceitas as chaves uid, gid, detached, mounts, restart, exec_tmp_mib e ports. Cada porta é um objeto com os inteiros host e container e é publicada em 127.0.0.1. Cada montagem é um objeto com kind ("bind" ou "volume"), source, target e read_only (booleano). Montagem gravável, rede nomeada ou outra política de download exigem escolha explícita. O código de saída e diagnóstico do motor determinam o sucesso; carregar o plano não verifica existência de imagem, rede ou volume.

### Ciclo de vida e observação finita

Use ContainerEngine::open(executable) com o caminho absoluto de um CLI confiável. Os métodos start, stop, inspect e remove continuam disponíveis. Os novos métodos `logs_tail(name, lines, timeout_ms)` (0–10.000 linhas), `stats(name, timeout_ms)` (uma amostra, sem streaming), `restart(name, timeout_ms)` e `wait(name, timeout_ms)` complementam a API. Pare/remova um contêiner explicitamente quando necessário; fechar handles só libera recursos do Mikasa. O timeout do cliente não encerra um contêiner que roda independentemente.

### Imagem scratch minúscula

Veja o [exemplo container-scratch](https://github.com/liy77/mikasa/tree/main/examples/native/container-scratch) no repositório: executável AOT autônomo Linux x86-64, sem sistema operacional base ou broker de serviços, e layout OCI reproduzível criado com um empacotador que usa apenas a biblioteca padrão Python. O exemplo verificado gerou **618 B de executável**, **475 B de camada compactada** e **1.529 B (1,49 KiB) de conteúdo total dos arquivos OCI**. Dois layouts ficaram idênticos byte a byte; o ELF rodou diretamente no Linux. Os tamanhos são desse exemplo mínimo, não uma garantia geral; não foi usado daemon Docker/Podman para testar a execução da imagem OCI. Outros alvos nativos ou programas que precisem de serviços Astra/bibliotecas compartilhadas não são suportados por esse empacotador scratch.

## Monitoramento e configuração de contêineres em execução

As operações tipadas usam o CLI do motor e retornam estados explícitos. Atuam em um único contêiner escolhido por nome ou ID, sem shell, e não iniciam, param, baixam ou criam contêineres implicitamente.

```mika
import { ContainerEngine } from @containers

func main() {
    engine = ContainerEngine::open("docker")
    sample = engine.sample("demo", 5000)
    if sample.valid() {
        println(sample.memory_used_bytes())
        println(sample.memory_limit_bytes())
        println(sample.cpu_milli_percent())
        println(sample.pids())
    }
    config = engine.inspect_resources("demo", 5000)
    if config.valid() { println(config.cpu_milli()) }
    _closed = engine.close()
}
```

Escolha o executável confiável instalado (por exemplo, caminho absoluto ou docker.exe no Windows). Em AOT hospedado os métodos executam no host de serviços, não diretamente por chamadas de sistema autônomas.

| Método ContainerStats | Significado |
| --- | --- |
| valid() / status() | Amostra interpretada ou erro; estado 0 significa sucesso |
| memory_used_bytes() / memory_limit_bytes() | Memória em bytes, conforme informada pelo CLI |
| cpu_milli_percent() / memory_milli_percent() | 1.000 unidades por ponto percentual (12,5% = 12.500) |
| pids() | Quantidade de PIDs/tarefas informada |
| network_received_bytes() / network_sent_bytes() | Bytes recebidos/enviados informados |
| block_read_bytes() / block_written_bytes() | Bytes de leitura/escrita de bloco informados |

`sample(name, timeout_ms)` executa `stats --no-stream --format json -- NAME`. Suporta objeto JSON do Docker e array JSON unitário do Podman. Campos ausentes ou indisponíveis retornam -1, não zero. O CLI muitas vezes arredonda bytes em unidades SI/IEC; o parser converte para bytes, **não** recupera o contador exato do cgroup. No Docker Linux o CLI exclui parte do cache de arquivos; o Podman pode contabilizar de outra maneira. CPU e memória são amostras, sem intervalo de coleta garantido; CPU pode ultrapassar 100% usando vários núcleos. Contêineres parados ou motores sem os respectivos contadores podem retornar valores indisponíveis.

| Método ContainerInspect | Significado |
| --- | --- |
| valid() / status() | Configuração interpretada ou erro |
| memory_limit_bytes() / memory_swap_limit_bytes() | Limites configurados de memória e memória+swap |
| cpu_milli() / pids_limit() | Milésimos de CPU e limite de PIDs configurados |
| running_state() | 1 rodando, 0 não rodando, -1 indisponível |
| pid() / exit_code() | PID e código de saída informados |
| restart_mode() | 0 sem reinício, 1 em falha, 2 sempre, 3 exceto se parado, -1 desconhecido |
| restart_max_retries() | Quantidade de tentativas configurada |

`inspect_resources(name, timeout_ms)` solicita explicitamente um contêiner via JSON de inspect. Os valores refletem configuração, não consumo. Zero em memória ou CPU indica ausência de limite explícito quando retornado pelo motor. Para memória+swap e PIDs, -1 significa ilimitado (valor do motor) e -2 indisponível; nos demais campos -1 significa indisponível. Confira valid() primeiro. Suporta NanoCpus ou quota/período de CPU. Nem todos os motores e versões informam todos os campos. Nenhum dado de ambiente secreto do JSON bruto é retornado pela API tipada.

`update_resources(name, cpu_milli, memory_mib, swap_total_mib, pids, timeout_ms)` altera deliberadamente os limites de um contêiner Linux existente. CPU/PIDs 0 significa não alterar; memória/swap precisam ser ambos 0 (não alterar) ou um par válido. CPU aceita 100–64.000 milésimos de CPU; memória 16–1.048.576 MiB; memória+swap precisa ser pelo menos a memória e até 1.048.576 MiB; PIDs 16–4.096. Sem nenhuma alteração solicitada, a chamada é recusada. Utiliza-se o mesmo argumento decimal --cpus do ContainerPlan (250 milésimos = 0.250), sem mistura de NanoCPUs com quota/período explícitos. Os argumentos de memória e memória+swap são sempre passados juntos; não se solicita padrão implícito do motor nem swap ilimitado. O Docker documenta memória e memória+swap iguais como desativação de swap adicional; o Podman documenta o total maior que a memória, portanto escolha explicitamente um total maior quando exigido pelo Podman. Uma recusa do motor é retornada sem alteração. O motor pode recusar configurações em cgroups incompatíveis ou se o novo limite de memória estiver abaixo do consumo. Não há fallback nem tentativa automática.

```mika
import { ContainerEngine } from @container
func main() {
    engine = ContainerEngine::open("docker")
    result = engine.update_resources("demo", 500, 256, 512, 64, 5000)
    println(result.status())
    result.close()
    _closed = engine.close()
}
```

`set_restart_policy(name, policy, max_retries, timeout_ms)` aceita "no", "always", "unless-stopped" ou "on-failure". Apenas on-failure permite tentativas diferentes de zero, 1–1.000. Zero omite essa contagem. As duas APIs de alteração retornam o ContainerResult existente, com código de saída e diagnóstico real; código 0 significa aceite, não comprovação da aplicação pelo cgroup. A política de reinício pode provocar reinicializações futuras; alterar recursos pode interromper um aplicativo ativo. Esses métodos não são um mecanismo de isolamento.

As amostras tipadas aceitam até 65.536 bytes de JSON; respostas grandes, malformadas ou de vários contêineres falham, e erros do processo preservam seu código. Valem os limites de captura e timeout de 1–60.000 ms. Consulte as referências oficiais [Docker stats](https://docs.docker.com/reference/cli/docker/container/stats/), [Docker update](https://docs.docker.com/reference/cli/docker/container/update/), [Podman stats](https://docs.podman.io/en/stable/markdown/podman-stats.1.html) e [Podman update](https://docs.podman.io/en/stable/markdown/podman-update.1.html) para as diferenças por plataforma. Os testes executam um subprocesso real que fornece JSON conhecido e valida os argumentos exatos, não um daemon.

### Operações adicionais do motor

`pause(name,timeout_ms)` e `unpause(name,timeout_ms)` pausam e retomam
um container existente. `networks(timeout_ms)` e `volumes(timeout_ms)`
listam redes e volumes. São chamadas reais ao CLI configurado, sem shell,
com o nome depois de `--`; feche o resultado. As métricas estruturadas
também reconhecem os campos Podman `net_io` e `block_io`.
