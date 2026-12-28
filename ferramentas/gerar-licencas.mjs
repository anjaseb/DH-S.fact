// Junta as licenças dos componentes de terceiros que vão no instalador.
import { readFileSync, writeFileSync, readdirSync, existsSync, statSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';

const textos = (pasta) =>
  existsSync(pasta)
    ? readdirSync(pasta)
        .filter((f) => /^(licen[cs]e|copying|notice)/i.test(f) && statSync(join(pasta, f)).isFile())
        .map((f) => readFileSync(join(pasta, f), 'utf8').trim())
    : [];
const bloco = (nome, licenca, pasta) =>
  [`==== ${nome} — ${licenca || 'ver texto'} ====`, ...textos(pasta)].join('\n\n');

const meta = JSON.parse(
  execFileSync(
    'cargo',
    ['metadata', '--format-version', '1', '--manifest-path', 'src-tauri/Cargo.toml', '--filter-platform', 'x86_64-pc-windows-msvc'],
    { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 },
  ),
);
// Só os pacotes ligados ao programa nesta plataforma.
const usados = new Set(meta.resolve.nodes.map((n) => n.id));
const rust = meta.packages
  .filter((p) => p.source && usados.has(p.id))
  .map((p) => bloco(`${p.name} ${p.version}`, p.license, dirname(p.manifest_path)));

const lock = JSON.parse(readFileSync('package-lock.json', 'utf8'));
const js = Object.entries(lock.packages)
  .filter(([caminho, p]) => caminho && !p.dev && existsSync(caminho))
  .map(([caminho, p]) => bloco(`${caminho.replace(/^.*node_modules\//, '')} ${p.version}`, p.license, caminho));

const extra = [bloco('PDF.js', 'Apache-2.0', 'src/vendor/pdfjs'), bloco('PDF.js (módulos wasm)', '', 'src/vendor/pdfjs/wasm')];

const todos = [...rust, ...js, ...extra];
writeFileSync('src-tauri/LICENCAS-TERCEIROS.txt', 'Componentes de terceiros incluídos no DH s.fact\n\n' + todos.join('\n\n') + '\n');
console.log(`Licenças: ${todos.length} componentes.`);
