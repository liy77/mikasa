# Fluxos de bytes nativos do Astra

[English](../en/astra-native-streams.md)

As operações básicas abaixo foram introduzidas no backend **nativo Linux x86-64**; veja também o suporte Windows e as extensões de I/O ao final. O Astra gera um
ELF diretamente, sem Cargo, rustc, libc, subprocesso ou VM para executar o
programa. A linguagem continua sem ponteiros brutos: o programa acessa um
banco privado de exatamente **1 MiB**, inicialmente zerado, por índices.
O banco é compartilhado pelas funções do programa, mas pertence ao processo:
cada execução começa com o seu. Não há fatias emprestadas nem referências
que possam sobreviver a uma chamada. O banco é gravável e não executável.

Um intervalo `(offset, len)` precisa caber inteiro no banco. Somente um
intervalo de comprimento zero pode começar no índice 1048576. Os limites são
validados antes de acessar a memória ou pedir ao kernel que a leia/escreva.
Um argumento fora dos limites encerra o processo com status 2, assim como
falha ao abrir, ler ou escrever. Não confunda ausência de entrada com erro:
uma leitura bem-sucedida pede ao kernel até `len` bytes e retorna o número
efetivamente lido. Com `len > 0`, o retorno 0 indica fim de entrada.

| Operação | Resultado |
| --- | --- |
| `native_argc()` | Número de argumentos, excluindo o nome do programa. |
| `native_arg_load(indice, offset, limite)` | Copia um argumento para o banco e devolve seu tamanho em bytes; não inclui terminador. Exceder o limite é erro. |
| `native_open_arg(indice)` | Interpreta o argumento como caminho de arquivo, abre apenas para leitura e o seleciona como entrada. Fecha o arquivo selecionado anteriormente, se houver. |
| `native_read(offset, len)` | Lê até `len` bytes da entrada escolhida; sem arquivo selecionado, lê de stdin. |
| `native_byte_get(offset)` | Retorna o byte como inteiro de 0 a 255. |
| `native_byte_set(offset, byte)` | Escreve um inteiro de 0 a 255. |
| `native_base64_pairs(origem, destino, len, tabela)` | Codifica trincas completas usando uma tabela de pares verificada. |
| `native_base64_unpairs(origem, destino, len, tabela)` | Decodifica quartetos comuns até uma entrada inválida; retorna os bytes de entrada consumidos. |
| `native_move(destino, origem, len)` | Copia um intervalo no banco, inclusive quando há sobreposição. |
| `native_write(offset, len)` | Escreve em stdout, repetindo escritas parciais. |
| `native_exit(status)` | Encerra imediatamente com status de 0 a 255. |

Todos os argumentos são `int`. Esses nomes são operações do backend; não
são bibliotecas da VM nem estão disponíveis no JIT ou no transpilador. Em
`#[needs(...)]`, consultar argumentos requer `env`, abrir arquivo requer
`fs` e `env`, e encerrar requer `process`. Leitura, escrita e acesso ao
banco requerem `io`. `Pure<T>` não permite nenhuma dessas operações.
Isso verifica a declaração de efeitos, não restringe quais arquivos o
processo pode ler no sistema operacional.

As operações de pares são auxiliares de baixo nível usadas por `@base64`,
não codecs de fluxo completos. O codificador exige `len` múltiplo de 3 e
uma tabela de 8192 bytes com 4096 entradas de dois bytes indexadas pelo valor
de 12 bits. O decodificador exige `len` múltiplo de 4 e uma tabela de 131072
bytes com 65536 entradas little-endian indexadas por
`primeiro_byte + 256 * segundo_byte`; valores acima de 4095 o fazem parar
antes do quarteto. O chamador preenche as
tabelas e trata padding e validação canônica da cauda. Origem, destino e
tabela são verificados antes da escrita; o destino não pode se sobrepor às
entradas. Intervalo, sobreposição ou comprimento inválido encerra com status 2.
As duas operações também funcionam em código nativo Windows x86-64; não estão
disponíveis na VM ou no JIT.

[`grep.mika`](../../examples/native/grep.mika) usa essas operações para procurar
texto de forma incremental, preservando os bytes originais da saída. O
exemplo envia linhas inteiras diretamente do buffer de leitura e só guarda
um fragmento se a linha atravessar a próxima leitura. Veja
[como compilar e usar o exemplo](astra-utilities.md#grep-independente-escrito-em-mikasa).

## I/O direto do sistema operacional (Linux e Windows)

O PE nativo independente Windows x86-64 aceita todas as operações da tabela
acima, inclusive native_argc, native_arg_load e native_open_arg. Na partida,
ele separa a linha de comando do Windows com as regras usuais de aspas e
guarda os argumentos em UTF-8. Sem arquivo selecionado, a leitura usa stdin
herdado. As novas APIs usam o mesmo banco de bytes verificado,
sem transpilador Rust e sem expor ponteiros ou handles do sistema.

| Operação | Resultado |
| --- | --- |
| `native_buffer_fill(offset, len, byte)` | Preenche o intervalo verificado com um byte de 0 a 255; aceita um intervalo vazio no fim do banco. |
| `native_env_get(name_offset, name_len, dest_offset, capacity)` | Copia o valor para um intervalo verificado e devolve o tamanho em bytes, sem NUL. Vazio = 0; ausente = -1; espaço insuficiente = -2; chave inválida, erro do SO ou de codificação = -3. |
| `native_process_run(path_offset, path_len)` | Executa e aguarda um caminho explícito, sem shell, busca PATH ou argumentos adicionais; herda o ambiente. Retorna status não negativo ou erro negativo do SO. No Linux, sinal retorna 256 + sinal. |

Chaves de ambiente devem ter 1..255 bytes sem NUL nem sinal de igual; caminhos
de processo 1..4095 bytes sem NUL. No Linux são bytes do SO; Windows converte as
chaves/caminhos de UTF-8 para UTF-16 e o valor de volta a UTF-8, recusando
codificação inválida. A consulta de ambiente valida os dois intervalos antes
do acesso, preserva o destino se o espaço for insuficiente e distingue
valor vazio de ausente. O processo usa pipe close-on-exec e wait4 no Linux
para distinguir falha de execução de retorno do filho; no Windows usa
CreateProcessW, WaitForSingleObject e GetExitCodeProcess e fecha ambos os
handles. Não há shell ou API de argumentos do filho; a espera é síncrona.

### Clientes TCP e UDP IPv4 conectados

| Operação | Resultado |
| --- | --- |
| `native_tcp_connect(ipv4, port)` / `native_udp_connect(ipv4, port)` | Conecta IPv4 numérico e porta: 0 ou erro negativo do SO. Feche antes de reconectar no mesmo protocolo. |
| `native_tcp_send(offset, len)` / `native_udp_send(offset, len)` | Envia bytes do banco: quantidade real enviada ou erro negativo. TCP pode enviar parcialmente; repita até enviar tudo. |
| `native_tcp_recv(offset, len)` / `native_udp_recv(offset, len)` | Recebe bytes no banco. TCP retorna 0 em EOF para tamanho não zero; UDP permite datagrama vazio. Datagramas UDP maiores que o espaço são consumidos e indicados por erro negativo. |
| `native_tcp_close()` / `native_udp_close()` | Fecha socket atual: 0 ou erro negativo. Socket ausente ou já fechado gera erro. |

IPv4 usa valor aritmético de 0..4294967295 (127.0.0.1 = 2130706433), porta
1..65535. Um cliente TCP e um UDP por processo; sem DNS, TLS, listener ou
handles arbitrários. Conectar/enviar/receber usam sockets não bloqueantes e
poll do SO de até cinco segundos por chamada. Valores negativos são códigos
do SO (errno do Linux ou Winsock), não enum portável. Linux usa syscalls
diretas com close-on-exec e MSG_NOSIGNAL. Windows 8+ resolve uma tabela fixa
de funções Winsock exclusivamente de ws2_32.dll no System32, sem DLL ou
símbolos escolhidos pelo programa.

O banco e estado do I/O continuam privados do processo. Programas que criam
workers nativos ainda rejeitam essas operações. Perfis hosted fechados não ganham
acesso a ambiente, processos ou rede. Fill requer io, ambiente env+io,
processo process+env, conectar/fechar net e transferir dados net+io. São
efeitos estáticos, não sandbox de permissões do SO. As antigas chamadas diretas ao SO permanecem específicas do AOT. Os quatro helpers do banco (get, set, move, fill) também estão disponíveis na VM e JIT. Para TCP/UDP multi-handle, servidores, DNS, I/O de arquivos e processos, TLS, MQTT, QUIC e HTTP(S) nos três backends Astra, consulte [serviços nativos compartilhados](native-services.md). O transpilador Rust é separado.
