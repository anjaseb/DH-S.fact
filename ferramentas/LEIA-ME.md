# Ferramentas do produtor

Servem para a assinatura do software (`jwsSoftwareSignature`), que usa a chave do **produtor** (nós),
diferente da chave do **contribuinte**, que a AGT emite no Portal do Contribuinte.

Precisam só do Node.js (já instalado para o projecto). Não instalam nada.

1. Gerar as chaves, numa pasta **fora** do repositório:

       node ferramentas/gerar-chaves-produtor.mjs C:\dh-sfact-chaves

   Envie `chave-publica-produtor.pem` à AGT ao registar o software no Portal do Parceiro.
   Guarde cópias seguras da chave privada. Se for exposta, tem de ser revogada no portal.

2. Depois de a AGT atribuir o número de certificação, calcular a assinatura:

       node ferramentas/assinar-software.mjs C:\dh-sfact-chaves\chave-privada-produtor.pem --id "DH s.fact" --versao 0.5.0 --validacao <n.º> --saida software-assinado.json

   O ficheiro tem o `softwareInfoDetail` (productId, productVersion e softwareValidationNumber, como na
   documentação da AGT) e o `jwsSoftwareSignature` (cabeçalho `{"typ":"JOSE","alg":"RS256"}`). Importe-o
   em Definições > Ligação à AGT.
   A assinatura não é secreta e pode ir para o repositório; a chave privada nunca.
   Cada nova versão do programa (`productVersion`) pede uma nova assinatura.

## Actualizações assinadas do programa (passo 11, parte 2)

Usam uma chave **diferente** das de cima: a chave de actualização. A privada assina cada versão
publicada; a pública vai no programa e é com ela que cada instalação verifica o que descarrega.

1. Gerar o par de chaves, fora do repositório:

       npx tauri signer generate -w C:\dh-sfact-chaves\actualizacao.key

   (pede uma senha; guarde-a à parte). Criam-se `actualizacao.key` (privada) e `actualizacao.key.pub`.
2. Gravar a chave pública na configuração:

       node ferramentas/definir-chave-actualizacao.mjs C:\dh-sfact-chaves\actualizacao.key.pub

   e enviar a alteração de `src-tauri/tauri.conf.json` para o GitHub.
3. No GitHub: Settings > Secrets and variables > Actions, criar `TAURI_SIGNING_PRIVATE_KEY`
   (conteúdo do ficheiro `actualizacao.key`) e `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (a senha).
4. Para publicar uma versão: subir a versão nos três sítios (`package.json`, `src-tauri/Cargo.toml`,
   `src-tauri/tauri.conf.json`), enviar, e criar a etiqueta (por exemplo `git tag v0.12.0` e
   `git push origin v0.12.0`). O workflow "Publicar versão" compila, assina e cria a Release com
   o instalador, a assinatura e o `latest.json`.

Se a chave privada de actualização se perder, nenhuma instalação existente aceita versões novas:
tem de se instalar à mão uma versão com uma chave pública nova. Guarde cópias seguras.
