// Gera o latest.json que o programa lê para saber se há versão nova.
// Uso: node ferramentas/gerar-latest.mjs --pasta <pasta do instalador> --url-base <endereço público> --saida latest.json [--notas "texto"]
// A pasta tem de ter o instalador (*-setup.exe) e a assinatura (*-setup.exe.sig) criados pelo `tauri build`.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const arg = (n) => {
  const i = process.argv.indexOf('--' + n);
  return i > 0 ? process.argv[i + 1] : undefined;
};
const pasta = arg('pasta');
const base = arg('url-base');
const saida = arg('saida') || 'latest.json';
if (!pasta || !base) {
  console.error('Faltam --pasta e --url-base.');
  process.exit(1);
}
const conf = JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8'));
const ficheiros = readdirSync(pasta);
const exe = ficheiros.find((f) => f.endsWith('-setup.exe'));
if (!exe || !ficheiros.includes(exe + '.sig')) {
  console.error('Não encontrei o instalador e a respectiva assinatura (.sig) em ' + pasta);
  process.exit(1);
}
const latest = {
  version: conf.version,
  notes: arg('notas') || 'Nova versão do DH s.fact.',
  pub_date: new Date().toISOString(),
  platforms: {
    'windows-x86_64': {
      signature: readFileSync(join(pasta, exe + '.sig'), 'utf8').trim(),
      url: base.replace(/\/$/, '') + '/' + encodeURIComponent(exe),
    },
  },
};
writeFileSync(saida, JSON.stringify(latest, null, 2) + '\n');
console.log('Criado ' + saida + ' para a versão ' + conf.version + ' (' + exe + ').');
