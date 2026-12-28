// Gera o par de chaves RSA do PRODUTOR do software (usado só para o jwsSoftwareSignature).
// A chave privada fica fora do repositório. A chave pública é enviada à AGT no Portal do Parceiro.
//
// Uso:  node ferramentas/gerar-chaves-produtor.mjs <pasta-fora-do-repositorio>
import { generateKeyPairSync, createHash, createPublicKey } from 'node:crypto';
import { writeFileSync, existsSync, mkdirSync } from 'node:fs';
import { resolve, join, relative, isAbsolute, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const raiz = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const destino = process.argv[2] ? resolve(process.argv[2]) : null;
if (!destino) { console.error('Uso: node ferramentas/gerar-chaves-produtor.mjs <pasta-fora-do-repositorio>'); process.exit(1); }
const rel = relative(raiz, destino);
if (rel === '' || (!rel.startsWith('..') && !isAbsolute(rel))) {
  console.error('Recusado: a pasta de destino está dentro do repositório. A chave privada nunca deve ir para o repositório.');
  process.exit(1);
}
const priv = join(destino, 'chave-privada-produtor.pem');
const pub = join(destino, 'chave-publica-produtor.pem');
if (existsSync(priv) || existsSync(pub)) { console.error('Recusado: já existem chaves nessa pasta. Nada foi alterado.'); process.exit(1); }
mkdirSync(destino, { recursive: true });

const { privateKey, publicKey } = generateKeyPairSync('rsa', {
  modulusLength: 4096, // a AGT recomenda 4096 (mínimo 2048)
  publicKeyEncoding: { type: 'spki', format: 'pem' },
  privateKeyEncoding: { type: 'pkcs8', format: 'pem' },
});
writeFileSync(priv, privateKey, { mode: 0o600 });
writeFileSync(pub, publicKey);
const der = createPublicKey(publicKey).export({ type: 'spki', format: 'der' });
console.log('Chaves criadas em:', destino);
console.log('- chave-privada-produtor.pem  (SECRETA: guarde cópia segura, não envie a ninguém)');
console.log('- chave-publica-produtor.pem  (enviar à AGT no Portal do Parceiro)');
console.log('Impressão digital (SHA-256 da chave pública):', createHash('sha256').update(der).digest('hex'));
