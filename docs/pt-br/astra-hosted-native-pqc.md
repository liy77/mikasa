# Perfil AOT hospedado e fechado para ML-KEM-768

[English](../en/astra-hosted-native-pqc.md)

O perfil experimental compila um arquivo verificado para código de máquina em um ELF Linux x86-64, com o emissor direto do Astra. O processo Astra confiável usa o provedor AWS-LC para ML-KEM-768. Não usa VM, JIT ou transpilação para Rust, nem torna `pqc` disponível em `astra native` independente. No Windows, a rota explícita com Ubuntu WSL executa um ELF Linux, não um PE.

~~~sh
astra native-hosted-pqc --allow-ml-kem768 --trace examples/mikasa/ml-kem-768-hosted-aot.mika
# Windows x64 com Ubuntu WSL:
astra native-hosted-pqc --wsl --allow-ml-kem768 --trace examples/mikasa/ml-kem-768-hosted-aot.mika
~~~

A sintaxe restrita é a mesma do [perfil PQC hospedado com JIT](astra-jit-pqc.md): um `main`, variáveis imutáveis tipadas, operações nomeadas do provedor, checagem `assert_keys_equal` e saída literal. A opção de autorização do host é verificada antes da leitura do fonte e vale para uma execução. A rota não aceita imports de fontes, arquivos, rede, efeitos de ambiente, artefatos externos ou um ELF fornecido pelo usuário.

O processo ELF controla a sequência com variáveis locais em código de máquina e um canal privado e limitado. O host confere cada operação na ordem do plano verificado antes de chamar o provedor. Chaves privadas, segredos e bytes públicos ficam no host; chaves derivadas não se tornam bytes acessíveis ao ELF. Só após a saída bem-sucedida do ELF é que o host entrega o texto literal de saída. Não é uma API genérica para integrar bibliotecas externas, um transporte, nem uma sandbox para um ELF arbitrário. ML-KEM não autentica o outro lado.
