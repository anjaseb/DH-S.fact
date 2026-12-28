// Copia o Tesseract.js e os dados de português de node_modules para src/vendor/ocr (corre antes de compilar).
import { cpSync, mkdirSync, readdirSync } from 'node:fs';
const destino = 'src/vendor/ocr';
mkdirSync(destino, { recursive: true });
const copiar = (de, nome) => cpSync(de, `${destino}/${nome}`);
copiar('node_modules/tesseract.js/dist/tesseract.min.js', 'tesseract.min.js');
copiar('node_modules/tesseract.js/dist/worker.min.js', 'worker.min.js');
copiar('node_modules/@tesseract.js-data/por/4.0.0_best_int/por.traineddata.gz', 'por.traineddata.gz');
const core = 'node_modules/tesseract.js-core';
for (const f of readdirSync(core)) if (/^tesseract-core.*\.wasm(\.js)?$/.test(f)) copiar(`${core}/${f}`, f);
console.log('OCR copiado para ' + destino);
