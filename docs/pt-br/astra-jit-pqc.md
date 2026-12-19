# Perfil JIT Astra hospedado para ML-KEM-768

[English](../en/astra-jit-pqc.md)

Este comando experimental e explícito aceita somente código-fonte. Compila instruções verificadas do Mikasa para Wasm em memória e executa código de máquina com Cranelift. Nesta execução, o processo host mantém o provedor AWS-LC para ML-KEM-768. O script não roda no interpretador comum, no AOT direto, em Cargo ou no compilador Rust.

~~~text
cargo build --locked -p astra-vm --features jit --bin astra
astra jit-pqc --allow-ml-kem768 examples/mikasa/ml-kem-768-jit.mika
~~~

O arquivo aceita um import nomeado explícito de `pqc` e um `main` simples. Admite variáveis imutáveis, chamadas diretas ao provedor com `.unwrap()` e referências ao texto cifrado (`.0`) e ao segredo (`.1`) da tupla gerada. Chamadas, laços, imports ou artefatos fora desse perfil são recusados. É possível imprimir um literal simples, mas o perfil não expõe chaves ao código compilado. Até `derive_key_bytes` devolve uma referência opaca: não é o vetor de bytes da VM comum. A checagem `assert_keys_equal(&a, &b)` compara duas referências no host; uma divergência encerra a execução sem imprimir as chaves. É um teste funcional, não autenticação. As referências à chave pública e ao texto cifrado passam entre operações do provedor na mesma execução; não entram nem saem por arquivos ou rede. Para interoperar com os bytes completos, use a API VM/Rust comum.

Só a autorização explícita do host habilita esse comando. O `astra jit` comum, AOT independente, navegador, VM com autorização HTTP e formatos de artefato existentes não ganham acesso ao provedor. O tamanho do fonte, as operações, os valores do host e as instruções da execução têm limites. Os segredos ficam fora da memória e saída do Wasm, e o host descarta o armazenamento privado ao terminar, com ou sem erro. ML-KEM estabelece um segredo, mas não autentica o outro lado. Isso não é um transporte completo nem uma alegação de validação FIPS.
