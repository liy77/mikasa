export function asmSamples(pt){
  const t=(en,br)=>pt?br:en;
  const sample=(id,icon,name,hint,source,bits=0,args=[],locals=0)=>({id,icon,name,hint,source,bits,args,locals});
  return [
    sample('sum','calc',t('Sum in EAX','Soma em EAX'),t('Change 35 and observe the four little-endian bytes of the immediate.','Troque 35 e observe os quatro bytes do imediato em ordem little-endian.'),
      'mov eax, 7\nadd eax, 35\nret'),
    sample('wide','cpu',t('64-bit registers','Registradores de 64 bits'),t('Load R8 and multiply RAX by R8. REX prefixes select wide and extended registers.','Carregue R8 e multiplique RAX por R8. Os prefixos REX selecionam registradores de 64 bits e registradores estendidos.'),
      'mov r8, 0x100000000\nmov rax, 3\nimul rax, r8\nret'),
    sample('jump','branch',t('Compare and jump','Comparação e salto'),t('The assembler resolves the forward jump to done as a relative displacement.','O montador calcula a distância relativa do salto até done.'),
      'mov eax, -42\ncmp eax, 0\njge done\nneg eax\ndone:\nret'),
    sample('count','loop',t('Counting loop','Laço com contador'),t('Accumulate integers from 5 to 1. The backward jump uses a negative displacement.','Some os inteiros de 5 a 1. O salto para trás usa um deslocamento negativo.'),
      'mov ecx, 5\nxor eax, eax\nagain:\n  add eax, ecx\n  dec ecx\n  jnz again\nret'),
    sample('stack','anchor',t('Stack and memory','Pilha e memória'),t('Save a value on the stack, read it via RSP and restore the stack pointer.','Guarde um valor na pilha, leia usando RSP e restaure o ponteiro da pilha.'),
      'mov rdx, 42\npush rdx\nmov rax, [rsp]\npop rdx\nret'),
    sample('mask','segments',t('Masks and shifts','Máscaras e deslocamentos'),t('Select the second byte of a hexadecimal constant.','Isole o segundo byte de uma constante hexadecimal.'),
      'mov eax, 0x2A00\nshr eax, 8\nand eax, 0xFF\nret'),
    sample('module','code',t('First module','Primeiro módulo'),t('Edit the constants. The browser calls the exported run function and shows its result.','Edite as constantes. O navegador chama a função exportada run e mostra o resultado.'),
      'i32.const 6\ni32.const 7\ni32.mul',32),
    sample('params','calc',t('Integer parameters','Parâmetros inteiros'),t('The two inputs below are locals 0 and 1. Try changing either value.','Os dois campos abaixo são os locais 0 e 1. Altere os valores para testar.'),
      'local.get 0\nlocal.get 1\ni32.add',32,[18,24]),
    sample('choose','branch',t('Conditional selection','Seleção condicional'),t('The comparison produces an i32 condition. Select keeps the larger argument.','A comparação produz uma condição i32. A instrução select mantém o maior argumento.'),
      'local.get 0\nlocal.get 1\nlocal.get 0\nlocal.get 1\ni32.gt_s\nselect',32,[7,42]),
    sample('repeat','loop',t('Loop and locals','Laço e variáveis locais'),t('Sum 1 through n using an accumulator. A guard handles zero and negative inputs.','Some de 1 até n com um acumulador. O teste inicial trata zero e negativos.'),
      'block\n  local.get 0\n  i32.const 0\n  i32.le_s\n  br_if 0\n  loop\n    local.get 0\n    local.get 1\n    i32.add\n    local.set 1\n    local.get 0\n    i32.const 1\n    i32.sub\n    local.tee 0\n    br_if 0\n  end\nend\nlocal.get 1',32,[6],1),
    sample('memory','grid',t('Linear memory','Memória linear'),t('Store a word at byte offset 8 and read it back from the private memory page.','Grave uma palavra na posição 8 e leia o valor da página privada de memória.'),
      'i32.const 8\nlocal.get 0\ni32.store\ni32.const 8\ni32.load',32,[42]),
    sample('long','cpu',t('64-bit integers','Inteiros de 64 bits'),t('Multiply large integers without rounding to a floating-point value.','Multiplique inteiros grandes sem arredondar para ponto flutuante.'),
      'local.get 0\ni64.const 3\ni64.mul',64,['9007199254740993'])
  ];
}
