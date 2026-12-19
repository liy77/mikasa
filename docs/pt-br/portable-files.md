# Arquivos com limites e caminhos portáveis

[English](../en/portable-files.md)

As funções abaixo estão no módulo **fs** do transpilador Rust do Mikasa e da VM comum do Astra. Os atalhos já existentes mantêm o comportamento. O AOT direto, o JIT e o modo com ownership verificado do Astra não oferecem estas funções do sistema de arquivos do host.

| Função | Resultado |
| --- | --- |
| join_path(base, relative, style) | Result<String,String> |
| read_text_bounded(path, max_bytes) | Result<String,String> |
| list_sorted(path, max_entries) | Result<Vec<String>,String> |
| write_text_atomic(path, text) | Result<(),String> |

- **join_path** aplica os separadores do estilo posix, windows ou host. Aceita só um segundo caminho relativo, sem segmento de diretório pai ou prefixo de unidade/dispositivo do Windows. A operação é textual, não resolve os caminhos reais nem assegura que o alvo esteja contido numa pasta. Preserva a base, exceto pela forma das barras no estilo Windows. Outras regras de nomes e permissões cabem ao sistema.
- **read_text_bounded** lê um arquivo regular sem redirecionamento no componente final, com limite de 0 a 16 MiB. Texto vazio é sucesso. UTF-8 inválido e tamanho excedido são erros distintos. Um arquivo já maior que o limite é recusado, e se crescer durante a leitura a função lê no máximo o limite mais um byte para detectar o excesso. Não é uma fotografia coerente de um arquivo em escrita concorrente.
- **list_sorted** retorna os nomes UTF-8 imediatos, e não caminhos, em ordem comum de strings. Entrega a lista completa ou um erro. O limite do chamador é de até 4.096 entradas e até 1 MiB no total dos nomes. Não é uma fotografia de um diretório em mudança.
- **write_text_atomic** grava até 16 MiB de UTF-8 em uma pasta temporária nova ao lado do destino, sincroniza o arquivo temporário e realiza a substituição por uma única renomeação no mesmo sistema de arquivos. Se a preparação ou a renomeação falhar, não trunca o arquivo anterior nem publica uma substituição parcial. A limpeza da pasta temporária é feita quando possível. Não garante durabilidade após queda de energia, não coordena escritores concorrentes e não conserva modo, ACL ou identidade do arquivo anterior. Regras do sistema ou do compartilhamento podem impedir a substituição.

Os códigos incluem `invalid_path`, `invalid_byte_limit`, `byte_limit_exceeded`, `invalid_entry_limit`, `entry_limit_exceeded`, `invalid_utf8`, `invalid_utf8_name`, `not_found`, `not_regular_file`, `not_directory`, `permission_denied` e `io_error`. O retorno de erro não mostra o caminho nem o conteúdo recebido. Examine o Result antes de tratar uma escrita como concluída.

As três últimas funções requerem o efeito `fs` quando o código declara `needs`; `join_path` é pura. A anotação não concede permissões do sistema. As chamadas operam com a autoridade normal do processo. Verificar o componente final não impede corridas nas pastas acima dele nem substitui isolamento do sistema operacional.

Caminhos relativos seguem o diretório de trabalho do processo. O Astra começa na pasta da chamada; o Rust gerado e executado pelo Mikasa normalmente começa em `dist/rust`. Para comparar os backends no sistema real, use os mesmos caminhos absolutos autorizados. Arquivos de teste do Astra mantêm caminhos virtuais próprios.

## Teste com arquivos virtuais

A partir da raiz do repositório:

    astra test examples/mikasa/portable-fs.mika --file fixture/a.txt=examples/mikasa/portable-fs-a.txt --file fixture/z.txt=examples/mikasa/portable-fs-z.txt

O exemplo lista a.txt antes de z.txt, informa os dois limites rejeitados e substitui z.txt pelo texto replacement no ambiente virtual. Não altera as fontes dos arquivos de teste no disco. Não rode a mutação num diretório real se não quiser substituir o arquivo. O teste de integração roda os dois backends reais em diretórios descartáveis:

    python tests/portable_files_cli.py --mikasa path-to-mikasa --astra path-to-astra

## Perfil JIT de leitura com autorização explícita

Com o recurso `jit`, `astra jit-hosted-file` executa o mesmo subconjunto fechado em código de máquina gerado por Cranelift. O host confere e compila a fonte antes de ler o único caminho autorizado. O programa recebe um conjunto fixo de bytes UTF-8 para a execução; não pode abrir outros arquivos, listar ou escrever. A saída tem limite de 64 KiB e só é entregue após sucesso. Não usa VM ou WSL, não amplia o `fs` do JIT comum e não é uma sandbox.

```sh
astra jit-hosted-file tests/fixtures/hosted_file_main.mika --allow-read examples/mikasa/portable-fs-a.txt --trace
```

O limite fica no código como um literal de 0 a 65.536 bytes; o convidado não fornece caminho. Os códigos de erro são os mesmos do perfil nativo hospedado. O log identifica o caminho de execução sem imprimir o conteúdo do arquivo.
