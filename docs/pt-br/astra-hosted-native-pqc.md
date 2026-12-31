# Perfil AOT hospedado e fechado para ML-KEM-768

[English](../en/astra-hosted-native-pqc.md)

O perfil experimental compila um arquivo verificado para código de máquina em um PE Windows ou ELF Linux x86-64, com o emissor direto do Mikasa. O processo Astra confiável usa o provedor AWS-LC para ML-KEM-768. Não usa VM, JIT ou transpilação para Rust, nem torna `pqc` disponível em `astra native` independente. No Windows x86-64, o padrão é PE nativo; `--wsl` escolhe um ELF Linux no Ubuntu WSL. No Linux x86-64, o padrão é ELF.

~~~sh
astra native-hosted-pqc --allow-ml-kem768 --trace examples/mikasa/ml-kem-768-hosted-aot.mika
# ELF Linux opcional no Windows x64 com Ubuntu WSL:
astra native-hosted-pqc --wsl --allow-ml-kem768 --trace examples/mikasa/ml-kem-768-hosted-aot.mika
~~~

`mikasa run --allow-ml-kem768 ARQUIVO` inicia o mesmo perfil. `mikasa build --allow-ml-kem768 ARQUIVO` grava a imagem, que contém só identificadores opacos e não roda sozinha.

A sintaxe restrita é a mesma do [perfil PQC hospedado com JIT](astra-jit-pqc.md): um `main`, variáveis imutáveis tipadas, operações nomeadas do provedor, checagem `assert_keys_equal` e saída literal. A opção de autorização do host é verificada antes da leitura do fonte e vale para uma execução. A rota não aceita imports de fontes, arquivos, rede, efeitos de ambiente, artefatos externos ou um executável fornecido pelo usuário.

O processo nativo controla a sequência com variáveis locais em código de máquina e um canal privado e limitado. O host confere cada operação na ordem do plano verificado antes de chamar o provedor. Chaves privadas, segredos e bytes públicos ficam no host; chaves derivadas não se tornam bytes acessíveis ao programa compilado. Só após a saída bem-sucedida do processo nativo é que o host entrega o texto literal de saída. Não é uma API genérica para integrar bibliotecas externas, um transporte, nem uma sandbox para um executável arbitrário. ML-KEM não autentica o outro lado.
