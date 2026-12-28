// Calcula o jwsSoftwareSignature: assinatura RS256 do objecto softwareInfoDetail com a
// chave privada do PRODUTOR. Corre-se no computador do produtor, nunca no GitHub.
//
// Uso:
//   node ferramentas/assinar-software.mjs <chave-privada.pem> --id "DH s.fact" --versao 0.5.0 \
//        --validacao <número de certificação atribuído pela AGT>
//
// O softwareInfoDetail tem só estes três campos (productId, productVersion, softwareValidationNumber),
// como na documentação oficial da AGT. O cabeçalho JWS é {"typ":"JOSE","alg":"RS256"}.
//
// Não há valores por omissão: o número de certificação só existe depois de a AGT validar o software.
import { readFileSync, writeFileSync } from 'node:fs';
import { createPrivateKey, createPublicKey, sign, verify } from 'node:crypto';

const CABECALHO = '{"typ":"JOSE","alg":"RS256"}'; // igual ao de src-tauri/src/assinatura.rs e aos exemplos da AGT
const b64u = (b) => Buffer.from(b).toString('base64url'); // sem padding

const args = process.argv.slice(2);
const ficheiro = args[0];
const opt = (n) => { const i = args.indexOf('--' + n); return i >= 0 ? args[i + 1] : undefined; };
const id = opt('id'), versao = opt('versao'), validacao = opt('validacao'), saida = opt('saida');
if (!ficheiro || ficheiro.startsWith('--') || !id || !versao || !validacao) {
  console.error('Uso: node ferramentas/assinar-software.mjs <chave-privada.pem> --id <nome> --versao <x.y.z> --validacao <n.º AGT> [--saida ficheiro.json]');
  process.exit(1);
}

const chave = createPrivateKey(readFileSync(ficheiro));
if (chave.asymmetricKeyType !== 'rsa' || chave.asymmetricKeyDetails.modulusLength < 2048) {
  console.error('A chave tem de ser RSA com pelo menos 2048 bits.'); process.exit(1);
}
// O payload é o objecto softwareInfoDetail completo, compacto.
const detalhe = { productId: id, productVersion: versao, softwareValidationNumber: validacao };
const entrada = b64u(CABECALHO) + '.' + b64u(JSON.stringify(detalhe));
const assinatura = sign('sha256', Buffer.from(entrada), chave); // RSASSA-PKCS1-v1_5 + SHA-256
const jws = entrada + '.' + b64u(assinatura);
if (!verify('sha256', Buffer.from(entrada), createPublicKey(chave), assinatura)) { console.error('Falha ao verificar a assinatura criada.'); process.exit(1); }

const resultado = { softwareInfoDetail: detalhe, jwsSoftwareSignature: jws };
if (saida) { writeFileSync(saida, JSON.stringify(resultado, null, 2) + '\n'); console.log('Guardado em', saida); }
else console.log(JSON.stringify(resultado, null, 2));
