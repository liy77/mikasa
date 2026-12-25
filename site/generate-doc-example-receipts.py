"""Record the exact stdout/stderr of selected complete Mikasa docs examples.

Run explicitly: python3 site/generate-doc-example-receipts.py --mikasa /path/to/mikasa
No code execution happens during the site build, in CI, or in a visitor's browser.
"""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CASES = [
    ('deprecation-single','deprecation','deprecation.md',[0],['main.mika'],'native',True),
    ('deprecation-import','deprecation','deprecation.md',[1,2],['helpers.mika','main.mika'],'native',True),
    ('generic-first','generics','mikasa-generics.md',[0],['main.mika'],'native',False),
    ('properties-clamp','property-wrappers','property-wrappers.md',[0],['main.mika'],'vm',False),
    ('checked-score','checked','checked-programs.md',[0],['main.mika'],'vm',False),
    ('contracts-score','contracts','checked-programs.md',[0],['main.mika'],'vm',False),
    ('type-inference','types','types.md',[0],['main.mika'],'native',False),
    ('numeric-types','types','types.md',[1],['main.mika'],'vm',False),
    ('struct-repr','repr','repr.md',[0],['main.mika'],'vm',False),
    ('capabilities-next','capabilities','blood-inspiracao.md',[0],['main.mika'],'native',False),
    ('module-visibility','module-visibility','module-visibility.md',[0,1],['calculations.mika','main.mika'],'native',False),
    ('native-map','native-collections','native-collections.md',[0],['main.mika'],'native',False),
    ('wrapper-user','property-wrappers','property-wrappers.md',[1],['main.mika'],'vm',False),
]

def sha(data):
    return hashlib.sha256(data).hexdigest()

def snippets(doc, locale, indices):
    text = (ROOT/'docs'/locale/doc).read_text(encoding='utf8')
    codes = re.findall(r'^\x60\x60\x60(?:mika|mikasa)\s*\n(.*?)\n\x60\x60\x60$', text, re.M|re.S)
    return [codes[i] for i in indices]

def capture(binary, names, codes, backend):
    if not any('func main' in source for source in codes):
        raise ValueError('Incomplete example: no main')
    with tempfile.TemporaryDirectory(prefix='mikasa-doc-example-') as temp:
        project = Path(temp)
        for name, source in zip(names,codes):
            (project/name).write_text(source+'\n',encoding='utf8')
        command=['run','--backend',backend,'--no-services','main.mika']
        result=subprocess.run([str(binary),*command],cwd=project,timeout=20,
                              text=True,capture_output=True,check=False)
        if result.returncode:
            raise RuntimeError(f'{backend} failed: {result.stderr}')
        return {'backend':backend,'command':'mikasa '+' '.join(command),
                'stdout':result.stdout,'stderr':result.stderr.replace(temp,'<example>'),
                'exitCode':result.returncode}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mikasa',type=Path,required=True)
    args=parser.parse_args()
    binary=args.mikasa.resolve(strict=True)
    metadata={'format':1,'toolchainVersion':subprocess.check_output([str(binary),'--version'],text=True).strip(),
              'toolchainSha256':sha(binary.read_bytes()),'examples':[]}
    for id,page,doc,indices,names,backend,parity in CASES:
        for locale in ('en','pt-br'):
            codes=snippets(doc,locale,indices)
            result=capture(binary,names,codes,backend)
            if parity:
                vm=capture(binary,names,codes,'vm')
                assert (vm['stdout'],vm['stderr'],vm['exitCode'])==(result['stdout'],result['stderr'],result['exitCode'])
                result['verifiedAlso']=[vm['backend']]
            metadata['examples'].append(dict(id=id,page=page,locale=locale,doc=doc,indices=indices,files=names,
                    sourceHashes=[sha(code.encode()) for code in codes],**result))
    # Existing home capability snippet is complete and independently verified;
    # other home snippets are explanatory fragments or already show their output.
    source=(ROOT/'site/views/Home.mui').read_text(encoding='utf8')
    raw=re.search(r'CodeBlock\(class: "feature-code"\) \{\s*Code\(data_hlang: "mikasa"\) \{\s*Text\(("(?:[^"\\]|\\.)*")\)',source)
    code=ast.literal_eval(raw.group(1))
    metadata['examples'].append(dict(id='home-capability',page='',locale='en',files=['main.mika'],
                 sourceHashes=[sha(code.encode())],**capture(binary,['main.mika'],[code],'native')))
    (ROOT/'site/doc-examples.json').write_text(json.dumps(metadata,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
    print(f"Recorded {len(metadata['examples'])} complete localized examples")
if __name__=='__main__': main()
