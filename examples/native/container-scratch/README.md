# Minimal freestanding native container / Contêiner nativo mínimo

This example is Linux amd64 only. Build the standalone AOT application, then create a deterministic OCI image layout without installing or starting a container engine.

Este exemplo é somente para Linux amd64. Compile o aplicativo AOT autônomo e crie um layout de imagem OCI determinístico sem instalar ou iniciar um motor de contêineres.

```sh
# From this example directory / A partir desta pasta:
mikasa build main.mika --backend native --target linux-x86_64 -o app
python3 ../../../scripts/pack-native-oci.py app oci
python3 ../../../scripts/pack-native-oci.py app oci-second
diff -qr oci oci-second
```

On Linux amd64 the ELF can also be executed directly with `./app`. A Dockerfile is supplied for a **separate, explicit** build using a trusted, configured Docker or Podman engine. The OCI layout packer does not perform that operation. The builder refuses an existing output directory instead of replacing it.

No runtime Linux distribution, interpreter, shell, shared library or Astra service broker is included. The example was measured with an actual 618 B ELF, a 475 B gzip layer and 1,529 B (1.49 KiB) of OCI file contents. A repeated pack produced identical files. The application ran directly on Linux; daemon execution was not verified. File bytes are not filesystem allocation or compressed transport size. Other programs may have very different sizes.

No Linux amd64, o ELF também pode rodar diretamente com `./app`. O Dockerfile permite uma compilação **separada e explícita** com Docker ou Podman confiável e configurado. O empacotador OCI não realiza essa operação. A ferramenta recusa uma pasta de saída já existente.

Não inclui distribuição base, interpretador, shell, biblioteca compartilhada ou broker Astra. O exemplo medido gerou ELF de 618 B, camada gzip de 475 B e 1.529 B (1,49 KiB) de conteúdo dos arquivos OCI. A repetição gerou arquivos idênticos. O aplicativo rodou diretamente no Linux; a execução em daemon não foi verificada. O tamanho não corresponde à alocação no disco nem a um pacote de transporte. Outros programas podem ter tamanhos bem diferentes.

## Plan preview / Prévia do plano

The separate `plan.mika` prints the typed engine arguments only; it **does not** run a container. It needs the service-backed runtime, unlike the standalone application.

O arquivo separado `plan.mika` imprime apenas os argumentos tipados do motor; **não** roda contêineres. Requer o runtime com serviços, ao contrário do aplicativo autônomo.

```sh
mikasa run --backend native --services plan.mika
```
