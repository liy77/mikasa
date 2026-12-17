# Pacotes portáteis de fonte com ownership verificado

[English](../en/astra-owned-artifact.md)

```sh
astra build --owned examples/mikasa/owned-vec.mika -o demo.ast
astra check --owned demo.ast
astra run --owned demo.ast

# A mesma interface no CLI do Mikasa
mikasa vm build --owned examples/mikasa/owned-vec.mika -o demo.ast
mikasa vm check --owned demo.ast
mikasa vm run --owned demo.ast
```

O pacote `.ast` v3 guarda uma cópia das fontes Mikasa originais e da
configuração de alvo usada no build. Leve apenas o pacote para outra
máquina com uma versão compatível do Astra. Ele não precisa das fontes
originais no disco, de Cargo ou de rustc para rodar.

O build verifica o programa antes de gravar. Ao executar, o Astra
resolve os imports dentro do pacote, aplica o `#[config(...)]` do alvo
registrado, analisa o fonte e **refaz a verificação de efeitos e
ownership**. Só então habilita o heap verificado. O pacote não inclui
IR reduzida, operações privadas do compilador ou uma prova que o
interpretador possa aceitar sem conferir.

Com `check --owned`, o Astra refaz essa mesma verificação para um fonte
ou pacote, sem executar o programa nem criar um executável. Um programa
verificado ainda pode gerar erros em execução, como acessar um índice
inválido. Esse modo não aceita bytecode dinâmico, `--native` ou `--target`.

- Use `--owned` também na execução. A VM comum recusa esses pacotes;
  a rota verificada recusa os artefatos dinâmicos `.ast` antigos.
  O formato antigo continua disponível no fluxo comum.
- Empacote imports locais `.mika`/ `.crs` abaixo do diretório do fonte
  de entrada. O pacote não permite links simbólicos para os fontes,
  imports nativos do host, Rust ou Wasm. Um import ausente gera erro:
  a execução não procura substitutos no disco.
- O formato limita o arquivo a 8 MiB, o total de fontes a 2 MiB e
  cada fonte a 256 KiB, com no máximo 128 arquivos. Também limita
  aninhamento e o tamanho de expressões durante a leitura das fontes.
- O SHA-256 detecta corrupção, não autentica a autoria do pacote;
  qualquer pessoa pode editá-lo e recalcular o hash. O verificador
  continua obrigatório. Não é uma sandbox para código não confiável
  nem um substituto para autenticação.
