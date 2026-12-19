# Plano de compatibilidade de bibliotecas nativas do Astra

Estado: arquitetura proposta, não uma API liberada. Para suporte atual,
consulte a matriz e os testes de cada operação. Um programa aceito por
`mikasa run` ou `astra run` não comprova que a mesma chamada funciona em
`astra native` ou `astra jit`.

## O que os backends fazem hoje

- **AOT direto** emite instruções x64 e escreve PE32+/ELF64. O PE importa
  apenas operações selecionadas de `KERNEL32`; o ELF é PIE estático e
  não tem carregador dinâmico. Não há compilador Rust, linker ou VM para
  carregar bibliotecas do programa depois.
- **JIT** compila IR verificada para Wasm em memória e usa Cranelift para
  gerar código de máquina. O host oferece chamadas explícitas para saída,
  texto literal e armazenamento de vetores. Não executa o interpretador
  comum e não oferece FFI livre.
- O IR não descreve ainda documentos JSON, texto construído no programa,
  `Vec<Vec<String>>` ou chaves opacas de provedor. `Result` verificado
  usa um discriminante e uma carga escalar `int` ou `bool`. Trocar o nome
  do backend não resolve essas diferenças de representação.

Uma função Mikasa pura que usa apenas os tipos já aceitos pode cruzar
os backends sem recurso novo do host. Operações como contar escalares
Unicode ou linhas CSV **não** equivalem a materializar uma string, um
documento JSON tipado ou todas as células de uma tabela.

## Ordem de implementação

1. **Dados sem efeitos.** Primeiro, tipos verificados para strings UTF-8
   próprias, vetores/linhas de texto e resultados com carga não escalar
   em IR compartilhada. Preservar diferenças como JSON ausente, nulo e
   erro de tipo. Testar Unicode inválido, CSV com aspas/quebra de linha,
   limites e os mesmos resultados em cada backend. Não trocar um valor
   complexo por texto formatado ou por um inteiro sem tipo.
2. **Operações de host explicitamente admitidas.** O JIT pode exportar
   chamadas fixas via `Linker`; isso não adiciona automaticamente tais
   chamadas ao AOT. A extensão proposta referencia IDs fixos de função
   e tipos no IR, não nomes ou ponteiros construídos pelo programa.
   Recursos do host ficam em uma arena com tipo e validade por execução.
   Validar tamanho/tipo de entrada, limitar operações e descartar a arena
   também se houver trap, falta de combustível ou erro.
3. **AOT com provedor, explicitamente selecionado.** Manter o AOT
   freestanding como está. Se uma biblioteca precisar de código de host
   que não cabe no runtime atual, criar uma rota distinta de linkedição
   com o runtime aprovado e versionado por alvo. O programa continua
   gerado como máquina pelo Astra; apenas o runtime de biblioteca é
   vinculado. Não selecionar DLL por caminho do projeto ou do ambiente,
   baixar dependência indicada pelo programa ou iniciar uma VM como
   substituto. Uma versão inicial não deve aceitar código nativo
   arbitrário que diga implementar essa interface.
4. **Efeitos e provedores.** Arquivos limitados preservam as regras de
   caminho, leitura e gravação; acesso ao sistema de arquivos não é uma
   sandbox. HTTP exige concessão do host e o mesmo limite de origem,
   tamanho, prazo, cancelamento e contagem, sem redirecionamentos ou
   substituição pela API HTTP sem concessão. Limite de combustível do
   JIT não limita tempo de espera de uma chamada ao host. ML-KEM usa
   somente o provedor existente, com chaves privadas/segredos opacos,
   limpeza no descarte e mensagens de erro sem material secreto; não é
   necessário implementar aritmética criptográfica.

A rota com host é uma mudança de modelo de confiança, não uma sandbox
para PE/ELF arbitrário. AOT e JIT devem recusar módulos não admitidos
antes de executar ou gerar um arquivo, inclusive quando um nome de
função local coincide com uma importação reservada.

## O que conta como uma célula compatível

Para marcar uma operação, testar seu contrato completo na CLI da rota:
entrada válida e inválida, resultado de execução (não apenas build),
falha explícita sem fallback, e sem dependências ou side effects
fora da concessão quando aplicáveis. Rodar a imagem PE/ELF no alvo
declarado e o JIT com o recurso habilitado. O mesmo teste em duas
plataformas só vale para ambas se for executado nas duas.
