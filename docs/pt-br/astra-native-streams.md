# Fluxos de bytes nativos do Astra

[English](../en/astra-native-streams.md)

Estas operações existem no backend **nativo Linux x86-64**. O Astra gera um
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

[`grep.mika`](../../examples/native/grep.mika) usa essas operações para procurar
texto de forma incremental, preservando os bytes originais da saída. O
exemplo envia linhas inteiras diretamente do buffer de leitura e só guarda
um fragmento se a linha atravessar a próxima leitura. Veja
[como compilar e usar o exemplo](astra-utilities.md#grep-independente-escrito-em-mikasa).
