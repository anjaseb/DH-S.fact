// TODOS os dados do produtor. Preencha só este bloco: o resto é gerado (corre sozinho antes de compilar).
// Só a chave PÚBLICA do Supabase (anon ou publishable), nunca a secreta.
const DADOS = {
  dominio: 'dh-sfact-site-ngo3.vercel.app',          // ex.: 'exemplo.ao'
  supabaseUrl: 'https://jxoynwoirnyvxixhtcfu.supabase.co',      // ex.: 'https://abc.supabase.co'
  chavePublica: 'sb_publishable_KMkPT0a9FG0uKkwytD4Rcg_nHf0QGRx',
  produtorNome: 'DOMINGOS HUMBA – COMÉRCIO E PRESTAÇÃO DE SERVIÇOS, SU, LDA.',
  produtorNif: '5003085775',
  banco: { titular: 'DH', banco: 'Banco Millennium Atlântico', iban: 'AO06.0055.0000.17.88.05.87.10.19.5' },
  precoAnualKz: 100000,      // em kwanzas, sem separadores
  preco6MesesKz: 50000,
  chaveLicenca: 'MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA9poTF8gwIubVKet61vdMeQ3gvHdvGUhP7dfZP5RVq7DH+WK+SbqbLwk4PEO2Tz04AoNNHF4W4GHcmFOfL8u8VG1Tcm0q1G/1x8+ouqjt9fb/Sk7/O6TMjXgAzzL2imgqVDpSTgaFyvKKBfXIGb4QeKwu+u7tvTRXRPKs+GRWXkZub3+pg24nCRPni6DlpHj1JfCHg2/LnX/Cp2NH13xVPBy6EEml3UcY9mcgBc0nLsC3MIUDcFGjjS3w0UblEr8UOgwcardpJuVvUOHE6eBM8unyFOpLkFT1mm5HhxBSukiFFujZjwwjmPxndFgxiZp7TJi8tfQ52pmSTSPVam1uIwIDAQAB',     // chave PÚBLICA das licenças (criada em site-produtor/chaves.html)
  limiteUtilizadoresGratis: 0, // activos no plano grátis, contando o administrador (0 = sem limite)
};

import { writeFileSync } from 'node:fs';

const falhar = (m) => { console.error('ERRO: ' + m); process.exit(1); };
const t = (v) => v.trim();
const nome = t(DADOS.dominio).toLowerCase().replace(/^https:\/\//, '').replace(/\/+$/, '');
if (nome && !/^([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,}$/.test(nome))
  falhar(`Domínio inválido: "${DADOS.dominio}". Escreva só o nome, por exemplo exemplo.ao`);
const url = t(DADOS.supabaseUrl).replace(/\/+$/, '');
const chave = t(DADOS.chavePublica);
let papel = '';
try { papel = JSON.parse(Buffer.from(chave.split('.')[1], 'base64url')).role; } catch {}
if (chave.startsWith('sb_secret_') || papel === 'service_role') falhar('Essa é a chave SECRETA. Use a pública.');

const gerar = (caminho, texto) => writeFileSync(new URL('../' + caminho, import.meta.url),
  '// Gerado por ferramentas/definir-dominio.mjs. Não editar.\n' + texto + '\n');
const j = JSON.stringify;

gerar('src/js/dominio.js', `window.DOMINIO = ${j(nome ? 'https://' + nome : '')};\nwindow.LICENCAS = ${j({ url, chave })};\nwindow.LIMITE_UTILIZADORES = ${j(DADOS.limiteUtilizadoresGratis)};`);
gerar('src/js/produtor.js', `const PRODUTOR=${j({ nome: t(DADOS.produtorNome), nif: t(DADOS.produtorNif), supabaseUrl: url, supabasePublica: chave })};`);
const config = `const CONFIG=${j({ url: url || 'https://PROJECTO.supabase.co', chave: chave || 'CHAVE_PUBLICA' })};`;
gerar('web/config.js', config);
gerar('site-produtor/config.js', config);
gerar('web/planos/banco.js', `const BANCO=${j(DADOS.banco)};`);

writeFileSync(new URL('../src-tauri/src/licenca_dados.rs', import.meta.url),
  `// Gerado por ferramentas/definir-dominio.mjs. Não editar.\npub const URL: &str = ${j(url)};\npub const CHAVE: &str = ${j(chave)};\npub const CHAVE_LICENCA: &str = ${j(t(DADOS.chaveLicenca))};\npub const LIMITE: i64 = ${Math.max(0, Math.trunc(DADOS.limiteUtilizadoresGratis) || 0)};\n`);

// Os preços ficam na base de dados: correr este ficheiro no SQL Editor do Supabase.
const precos = [['anual', DADOS.precoAnualKz], ['semestral', DADOS.preco6MesesKz]]
  .filter(([, kz]) => Number.isFinite(kz) && kz > 0)
  .map(([c, kz]) => `update public.plano set preco_cent = ${Math.round(kz * 100)} where codigo = '${c}';`);
writeFileSync(new URL('../supabase/precos.sql', import.meta.url),
  '-- Gerado por ferramentas/definir-dominio.mjs.\n' + precos.join('\n') + '\n');

const falta = Object.entries({ ...DADOS, ...DADOS.banco })
  .filter(([, v]) => v === '' || v === 0).map(([k]) => k);
if (falta.length) console.warn('AVISO, por preencher: ' + falta.join(', '));
