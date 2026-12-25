# Manipulação de imagens (@image)

[English](../en/native-image.md)

A classe gerenciada Image armazena pixels RGBA8 verificados em memória real do host e usa image-rs 0.25.10 para decodificação, codificação PNG/JPEG/BMP/WebP/GIF e operações de imagem. A mesma classe para arquivos e pixels funciona na VM Astra, VM owned, JIT opcional, AOT nativo PE/ELF com serviços e transpilador Rust. Não executa programas externos nem simula GPU.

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

Os pixels são inteiros de `0..4294967295`, representando `0xRRGGBBAA` (vermelho, verde, azul, alfa). Coordenadas começam em zero no canto superior esquerdo. O leitor identifica formatos pela assinatura real, não pela extensão. PNG e WebP lossless preservam alfa; JPEG descarta alfa e tem compressão com perdas. Não há garantia de orientação EXIF ou conversão de perfil ICC.

| Método | Operação |
| --- | --- |
| `Image::create(width,height,rgba)` | Nova imagem RGBA8 preenchida |
| `Image::open(path)` | Decodifica PNG/JPEG/BMP/WebP/GIF de um arquivo regular |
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

## Operações avançadas: edição estilo Jimp

Os métodos de edição devolvem imagens independentes. Assim dá para reutilizar etapas e trabalhar com vários handles, sem depender de uma imagem global. `setPixel`, `fill` e `writeRgba` são exceções que alteram a própria imagem. Confira `valid()` e feche cada resultado intermediário quando terminar.

```mika
import { Image } from @image

func main() {
    original = Image::create(64,64,4278190335)
    logo = Image::create(12,12,4294967295)
    mask = Image::create(64,64,4294967295)
    softened = original.blur(3)
    tilted = softened.rotate(12.5)
    framed = tilted.contain(64,64)
    masked = framed.mask(mask)
    composed = masked.compositeWith(logo,8,8,0.75)
    adjusted = composed.contrast(0.2)
    if adjusted.valid() {
        println(adjusted.saveWebp("edited.webp"))
    }
    adjusted.close()
    composed.close()
    masked.close()
    framed.close()
    tilted.close()
    softened.close()
    mask.close()
    logo.close()
    original.close()
}
```

| Método | Operação e limites |
| --- | --- |
| `blur(radius)` | Desfoque box separável rápido, bordas estendidas, raio 0-64 pixels |
| `gaussian(sigma)` | Filtro gaussiano real, sigma 0.0-32.0 pixels |
| `rotate(degrees)` | Ângulo arbitrário horário, amplia tela, bilinear e fundo transparente |
| `rotateWith(degrees,filter,fill)` | Rotação filtro 0 vizinho próximo, 1 bilinear; fundo em RGBA |
| `mask(other)`, `maskAt(other,x,y)` | Multiplica alfa pela luminância BT.601 e alfa da máscara; origem (0,0) para mask |
| `maskAlpha(other)`, `maskAlphaAt(other,x,y)` | Multiplica alfa apenas pelo alfa da máscara |
| `composite(other,x,y)`, `compositeWith(other,x,y,opacity)` | Composição source-over; opacidade padrão 1.0, intervalo 0.0-1.0 |
| `brightness(amount)`, `contrast(amount)` | Ajuste RGB de -1.0 a 1.0; zero neutro |
| `opacity(amount)` | Multiplica alfa, fator 0.0-1.0 |
| `sepia()`, `threshold(level)` | Matriz sépia RGB ou limiar binário de luminância 0-255 |
| `pixelate(block)` | Média de blocos ponderada pelo alfa, tamanho 1-256 |
| `sharpen(amount)` | Nitidez com quatro vizinhos e borda estendida, fator 0.0-4.0 |
| `tint(rgba,amount)` | Interpola RGB para a cor RGB informada, fator 0.0-1.0; preserva alfa original |
| `contain(width,height)`, `containWith(width,height,filter,fill)` | Ajusta proporção dentro da tela solicitada; padrão Lanczos3 e fundo transparente centralizado |
| `cover(width,height)`, `coverWith(width,height,filter)` | Recorta proporcionalmente pelo centro e redimensiona; padrão Lanczos3 |

A rotação usa o centro da imagem, expande a tela e preserva cada byte em múltiplos de 90 graus. A interpolação dos demais ângulos e desfoques usa alfa pré-multiplicado para evitar franjas de cor transparente; o desfoque rápido arredonda cada passagem separável para precisão de byte. Resize filtrado também usa alfa pré-multiplicado; vizinho próximo preserva bytes exatos. Posições de composição e máscara podem ser negativas, são recortadas na região sobreposta e não alteram o exterior. Preto na máscara remove alfa; branco opaco preserva. `maskAlpha` ignora RGB. A composição usa alfa source-over real e opacidade definida. Brilho aproxima RGB de branco ou preto; contraste é centrado em 128. Operações de cor preservam alfa, exceto opacidade e máscara explícitas.

`contain` centraliza a imagem ajustada e compõe sobre o fundo escolhido. `cover` recorta pelo centro antes de redimensionar, evitando telas intermediárias gigantes quando as proporções diferem. Toda saída mantém os limites de 4096 pixels por dimensão e memória residente. Parâmetros float devem ser finitos; valores fora da faixa devolvem handle inválido sem alterar o original. O [exemplo avançado](../../examples/native/image_advanced.mika) verifica pixels, alfa, arquivos reais e rejeições na mesma API Image.

## Formatos adicionais

PNG e WebP lossless preservam RGBA; BMP grava V4 de 32 bits com alfa (outros leitores BMP podem ignorá-lo). JPEG descarta alfa e usa qualidade 1-100. GIF trata uma imagem estática de paleta: ao ler arquivo animado, só usa a primeira imagem; ao gravar, quantiza cor/transparência e não preserva animação. A classe não implementa timeline de animação, perfis de cor, orientação EXIF ou scripts de plugins arbitrários.

- `saveBmp(path)`, `saveWebp(path)` (VP8L lossless), `saveGif(path)` (estático).
- `Image::open(path)` e `Image::decode(buffer)` reconhecem assinaturas reais PNG, JPEG, BMP, WebP e GIF. Outros formatos devolvem -10.
- `encode(buffer,format)` usa 0 PNG, 1-100 qualidade JPEG, 101 BMP, 102 WebP lossless, 103 GIF estático. Erro de capacidade não modifica o Buffer.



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

`fromRgba(width,height,data)` exige exatamente width*height*4 bytes em ordem de linhas. `decode(data)` decodifica PNG/JPEG/BMP/WebP/GIF. `readRgba(output,offset)` e `writeRgba(input,offset)` transferem o tamanho exato do Buffer no deslocamento em bytes da imagem; uma operação fora dos limites falha antes de modificar. `encode(output,format)` usa PNG no formato 0, JPEG com qualidade 1–100, retorna bytes escritos e ajusta o tamanho do Buffer apenas no sucesso. Sem capacidade, o Buffer fica intacto. O pool de Buffer é menor que o limite de imagem; use transferências em blocos ou grave diretamente em disco.

## ABI de baixo nível (Astra)

Estas funções recebem handles e offsets/tamanhos verificados do banco de bytes. Prefira a classe.

- `image_create(w,h,rgba)`, `image_width(handle)`, `image_height(handle)`, `image_length(handle)`, `image_status(handle)`, `image_close(handle)`
- `image_get_pixel(handle,x,y)`, `image_set_pixel(handle,x,y,rgba)`, `image_fill(handle,rgba)`, `image_copy(handle)`
- `image_resize(handle,w,h,filter)`, `image_crop(handle,descriptor)` (descritor = quatro i64 little-endian x,y,w,h), `image_transform(handle,op)` (0 horizontal, 1 vertical, 2/3/4 rotação 90/180/270, 5 cinza, 6 inversão)
- `image_open(path,length)`, `image_save(handle,path,length,format)`
- `image_from_rgba(w,h,data,length)`, `image_read_rgba(handle,offset,output,length)`, `image_write_rgba(handle,offset,input,length)`, `image_decode(input,length)`, `image_encode(handle,output,capacity,format)`

- `image_blur(handle,radius)`, `image_gaussian(handle,sigma_bits)`, `image_rotate(handle,degrees_bits,filter,fill)`
- `image_composite(handle,descriptor)` (other handle, x, y, opacity bits), `image_mask(handle,mask,x,y)`, `image_mask_alpha(handle,mask,x,y)`
- `image_brightness(handle,amount_bits)`, `image_contrast(handle,amount_bits)`, `image_opacity(handle,amount_bits)`, `image_sepia(handle)`, `image_threshold(handle,level)`, `image_pixelate(handle,block)`, `image_sharpen(handle,amount_bits)`, `image_tint(handle,rgba,amount_bits)`
- `image_contain(handle,descriptor)` (width, height, filter, fill), `image_cover(handle,width,height,filter)`

Os argumentos bits são padrões IEEE f64 em i64; descritores têm quatro i64 little-endian.

## Desempenho

O motor de imagem usa código Rust compilado compartilhado entre os backends e filtros reais image-rs. O desfoque box usa somas deslizantes em dois passes O(pixels), sem custo proporcional ao raio por pixel. O gaussiano é mais caro; use blur quando preferir rapidez. O código nativo do programa atravessa a ABI uma vez por operação em bloco; prefira redimensionar, recortar, preencher e transferir blocos em vez de chamadas por pixel em grandes imagens. Ainda não há ganho medido desta biblioteca contra outra implementação; compare dimensões, filtro, formato de entrada/saída e tempo reais antes de afirmar superioridade.
