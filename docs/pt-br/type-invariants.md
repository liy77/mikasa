# Invariantes de tipos no Mikasa

[English](../en/type-invariants.md) · [Full guide / Guia completo](checked-programs.md)

Uma struct nomeada e não genérica pode declarar uma ou mais cláusulas
`invariant { condição }`. Cada cláusula deve ser uma expressão booleana pura
sobre seus campos `i64` (ou `int`), `f64` (ou `float`) e `bool`. Chamadas,
aliases de tipo nos campos, referências e outros membros não são aceitos
nessa primeira versão. As cláusulas conferem o valor em execução; não são
provas formais.

Veja `examples/mikasa/type_invariants.mika`. Há duas maneiras de construir
a struct: um literal local com todos os campos ou `Inventory::new(3, 5)`,
com valores na ordem da declaração. Os campos ficam disponíveis para leitura,
mas nenhum construtor ou acesso de escrita pode ignorar a verificação.

- Atribuição simples a um campo de uma variável local identificável
  (`inventory.quantity = 4`): a condição é avaliada no valor proposto antes
  da escrita.
- `inventory.set_quantity(4)`: atualização validada explícita. É a forma
  portátil para acessos indiretos e bindings inferidos por outras chamadas.
  Uma condição falsa gera erro em execução.
- `inventory.try_set_quantity(4)`: retorna `false` quando a condição fica
  falsa e mantém o valor anterior. Se for aceita, aplica a mudança e retorna
  `true`. Tipos incorretos e erros aritméticos não são silenciados.

Uma cláusula vê todos os campos da proposta, inclusive os que não mudaram.
Por isso, uma troca que precisa mudar dois campos ao mesmo tempo deve construir
outro valor completo primeiro, sem aplicar alterações intermediárias inválidas.
Os nomes `new`, `set_<campo>` e `try_set_<campo>` são gerados e reservados
nessa struct. Derivação de desserialização, `codable`, espalhamento de campos
(`..`), atribuição composta e referências mutáveis aos campos não fazem parte
do contrato portátil. Campos de structs com invariantes também não podem ser
capturados por `old(objeto.campo)` nesta versão; use um argumento escalar
explícito para reter o valor anterior. A segurança se refere ao código normal da linguagem,
não a código estrangeiro ou operações explicitamente inseguras.

O transpiler do Mikasa e o Astra comum verificam a mesma regra.
O Astra grava structs com invariantes no formato `.ast` v5 e mantém a
leitura dos formatos anteriores. Mikasa Native, JIT e `--owned` recusam
cláusulas de invariantes em vez de ignorá-las.
