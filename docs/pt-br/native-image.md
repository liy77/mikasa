# Manipulação de imagens (@image)

[English](../en/native-image.md)

A classe gerenciada Image armazena pixels RGBA8 verificados em memória real do host e usa image-rs 0.25.10 para decodificação, codificação PNG/JPEG e operações de imagem. A mesma classe para arquivos e pixels funciona na VM Astra, VM owned, JIT opcional, AOT nativo PE/ELF com serviços e transpilador Rust. Não executa programas externos nem simula GPU.

## Comece aqui

```mika
import { Image } from @image

func main() {
    original = Image::open("input.png")
    if original.valid() {
        preview = original.resize(256,256,4)
        if preview.valid() {
            println(preview.savePng("preview.png"))
            preview.close()
        }
        original.close()
    }
}
```

Execute fonte confiável com `mikasa run --services main.mika` em um host x86-64 suportado. Para VM use `mikasa run --backend vm main.mika`; para Rust, `mikasa run --backend rust main.mika`. O [exemplo portável](../../examples/native/image_manipulation.mika) cria, altera, salva e carrega arquivos PNG/JPEG reais, além de verificar pixels sem perdas.

## Métodos da classe Image

Os pixels são inteiros de `0..4294967295`, representando `0xRRGGBBAA` (vermelho, verde, azul, alfa). Coordenadas começam em zero no canto superior esquerdo. O leitor identifica PNG/JPEG pela assinatura real, não pela extensão. PNG preserva o alfa; JPEG descarta alfa ao salvar e tem compressão com perdas. Não há garantia de orientação EXIF ou conversão de perfil ICC.

| Método | Operação |
| --- | --- |
| `Image::create(width,height,rgba)` | Nova imagem RGBA8 preenchida |
| `Image::open(path)` | Decodifica PNG/JPEG de um arquivo regular |
| `status()`, `valid()` | 0 para handle ativo; negativo em erro; bool como atalho |
| `width()`, `height()`, `byteLength()` | Dimensões e bytes RGBA |
| `getPixel(x,y)`, `setPixel(x,y,rgba)` | Leitura/escrita de pixel com limites |
| `fill(rgba)` | Preenche a imagem existente |
| `copy()` | Cópia independente |
| `resize(width,height,filter)` | Nova imagem: 0 vizinho próximo, 1 triângulo, 2 Catmull-Rom, 3 gaussiano, 4 Lanczos3 |
| `crop(x,y,width,height)` | Nova imagem; recorte deve caber na entrada |
| `flipHorizontal()`, `flipVertical()` | Nova imagem espelhada |
| `rotate90()`, `rotate180()`, `rotate270()` | Nova imagem rotacionada no sentido horário |
| `grayscale()` | Tons de cinza com luminância inteira (77R+150G+29B+128)/256, preserva alfa |
| `invert()` | RGB invertido, preserva alfa |
| `savePng(path)`, `saveJpeg(path,quality)` | Grava arquivos reais; qualidade 1–100; 0 em sucesso |
| `close()` | Libera o recurso; invalida todas as cópias do handle |

Copiar o handle cria um alias; `copy()` copia os pixels. Transformações devolvem handles independentes sem mudar o original. Feche cada um quando terminar. Erros: -2 handle inválido/fechado, -3 parâmetro/limite inválido, -5 erro de E/S, -6 falta de capacidade, -9 limite de recurso, -10 codec/dados inválidos. Criação inválida mantém o código de erro em `status()`. Dimensão máxima 4096, até 64 imagens ativas, 128 MiB de pixels RGBA residentes; dados codificados limitados a 80 MiB. A decodificação valida dimensões e limites do decoder antes de alocar pixels. A gravação codifica antes de substituir o conteúdo do arquivo; um erro de E/S não garante troca atômica. Serviços nativos não são uma sandbox: use apenas código confiável.

## Buffers binários (Astra)

A VM Astra, VM owned, JIT opcional e AOT nativo com serviços oferecem também operações com [Buffer](native_services_buffer.md). O módulo Rust oferece a API de arquivo/pixel/transformação, sem os métodos Buffer do banco Astra.

```mika
import { Image } from @image
import { Buffer } from @buffer

func main() {
    raw = Buffer::fromBytes([255,0,0,255,0,0,255,255])
    image = Image::fromRgba(2,1,raw)
    png = Buffer::alloc(4096)
    println(image.encode(png,0))
    again = Image::decode(png)
    println(again.getPixel(1,0))
    again.close()
    image.close()
    png.free()
    raw.free()
}
```

`fromRgba(width,height,data)` exige exatamente width*height*4 bytes em ordem de linhas. `decode(data)` decodifica PNG/JPEG. `readRgba(output,offset)` e `writeRgba(input,offset)` transferem o tamanho exato do Buffer no deslocamento em bytes da imagem; uma operação fora dos limites falha antes de modificar. `encode(output,format)` usa PNG no formato 0, JPEG com qualidade 1–100, retorna bytes escritos e ajusta o tamanho do Buffer apenas no sucesso. Sem capacidade, o Buffer fica intacto. O pool de Buffer é menor que o limite de imagem; use transferências em blocos ou grave diretamente em disco.

## ABI de baixo nível (Astra)

Estas funções recebem handles e offsets/tamanhos verificados do banco de bytes. Prefira a classe.

- `image_create(w,h,rgba)`, `image_width(handle)`, `image_height(handle)`, `image_length(handle)`, `image_status(handle)`, `image_close(handle)`
- `image_get_pixel(handle,x,y)`, `image_set_pixel(handle,x,y,rgba)`, `image_fill(handle,rgba)`, `image_copy(handle)`
- `image_resize(handle,w,h,filter)`, `image_crop(handle,descriptor)` (descritor = quatro i64 little-endian x,y,w,h), `image_transform(handle,op)` (0 horizontal, 1 vertical, 2/3/4 rotação 90/180/270, 5 cinza, 6 inversão)
- `image_open(path,length)`, `image_save(handle,path,length,format)`
- `image_from_rgba(w,h,data,length)`, `image_read_rgba(handle,offset,output,length)`, `image_write_rgba(handle,offset,input,length)`, `image_decode(input,length)`, `image_encode(handle,output,capacity,format)`

## Desempenho

O motor de imagem usa código Rust compilado compartilhado entre os backends e filtros reais image-rs. O código nativo do programa atravessa a ABI uma vez por operação em bloco; prefira redimensionar, recortar, preencher e transferir blocos em vez de chamadas por pixel em grandes imagens. Ainda não há ganho medido desta biblioteca contra outra implementação; compare dimensões, filtro, formato de entrada/saída e tempo reais antes de afirmar superioridade.
