// Põe a chave PÚBLICA de actualização em src-tauri/tauri.conf.json.
// Uso: node ferramentas/definir-chave-actualizacao.mjs C:\dh-sfact-chaves\actualizacao.key.pub
// (a chave pública não é secreta e vai para o repositório; a privada nunca)
import { readFileSync, writeFileSync } from 'node:fs';

const origem = process.argv[2];
if (!origem) {
  console.error('Indique o ficheiro da chave pública (.key.pub).');
  process.exit(1);
}
const chave = readFileSync(origem, 'utf8').trim();
if (!chave || chave.includes('PRIVATE')) {
  console.error('Isto não parece uma chave pública. Nunca use aqui a chave privada.');
  process.exit(1);
}
const caminho = new URL('../src-tauri/tauri.conf.json', import.meta.url);
const conf = JSON.parse(readFileSync(caminho, 'utf8'));
conf.plugins.updater.pubkey = chave;
writeFileSync(caminho, JSON.stringify(conf, null, 2) + '\n');
console.log('Chave pública gravada em src-tauri/tauri.conf.json.');
