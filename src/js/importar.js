// Passo 9: ler uma factura de compra (PDF ou fotografia). Só preenche o formulário; quem grava é a pessoa.
function lerTextoFactura(texto,fornecedores){
  const limpo=texto.toUpperCase();
  // O PDF também traz o NIF do comprador: por isso procuram-se os NIF dos fornecedores registados.
  const achados=fornecedores.filter(f=>{
    const nif=String(f.nif||'').trim().toUpperCase().replace(/[^0-9A-Z]/g,'');
    return f.activo&&nif.length>=9&&new RegExp('(^|[^0-9A-Z])'+nif+'($|[^0-9A-Z])').test(limpo);
  });
  const docs=[...new Set((limpo.match(/\b(?:FT|FR|FA|FG|FS|NC) [A-Z0-9][A-Z0-9.\-]{0,30}\/\d{1,10}\b/g)||[]))];
  const d=limpo.match(/\b(\d{4}-\d{2}-\d{2}|\d{2}[\/-]\d{2}[\/-]\d{4})\b/);
  return {fornecedor:achados.length===1?achados[0]:null,documento:docs.length===1?docs[0]:'',varios:docs.length>1,data:d?d[1]:''};
}
// O motor de OCR só é carregado quando é preciso. Tudo vem do próprio programa, sem internet.
async function criarOcr(){
  if(!window.Tesseract)await new Promise((ok,falha)=>{
    const s=document.createElement('script');s.src='vendor/ocr/tesseract.min.js';
    s.onload=ok;s.onerror=()=>{s.remove();falha(new Error('O OCR não está incluído nesta instalação.'))};
    document.head.append(s);
  });
  const base=new URL('vendor/ocr/',location.href).href;
  return Tesseract.createWorker('por',1,{workerPath:base+'worker.min.js',corePath:base,langPath:base,workerBlobURL:false,cacheMethod:'none'});
}
async function reconhecer(telas){
  const ocr=await criarOcr();
  try{
    let t='';
    for await(const tela of telas)t+=(await ocr.recognize(tela)).data.text+'\n';
    return t.replace(/[ \t]+/g,' ');
  }finally{await ocr.terminate()}
}
function novaTela(largura,altura){
  const c=document.createElement('canvas');c.width=Math.round(largura);c.height=Math.round(altura);return c;
}
async function telaDaFoto(ficheiro){
  const img=await createImageBitmap(ficheiro),k=Math.min(1,2500/Math.max(img.width,img.height));
  const c=novaTela(img.width*k,img.height*k);
  c.getContext('2d').drawImage(img,0,0,c.width,c.height);img.close();return c;
}
// Lê o texto do PDF; se quase não houver, é uma digitalização e passa pelo OCR.
async function textoDoPdf(bytes,avisarOcr){
  const pdfjs=await import('../vendor/pdfjs/pdf.min.mjs');
  pdfjs.GlobalWorkerOptions.workerSrc='vendor/pdfjs/pdf.worker.min.mjs';
  const tarefa=pdfjs.getDocument({data:bytes,isEvalSupported:false,wasmUrl:new URL('vendor/pdfjs/wasm/',location.href).href});
  try{
    const pdf=await tarefa.promise,n=Math.min(pdf.numPages,5);let t='';
    for(let i=1;i<=n;i++){
      const c=await(await pdf.getPage(i)).getTextContent();
      t+=c.items.map(x=>x.str+(x.hasEOL?'\n':' ')).join('')+'\n';
    }
    if(t.trim().length>=30)return {texto:t.replace(/[ \t]+/g,' '),ocr:false};
    avisarOcr();
    async function* paginas(){
      for(let i=1;i<=n;i++){
        const pg=await pdf.getPage(i),b=pg.getViewport({scale:1});
        const v=pg.getViewport({scale:2500/Math.max(b.width,b.height)}),c=novaTela(v.width,v.height);
        await pg.render({canvas:c,viewport:v}).promise;yield c;
      }
    }
    return {texto:await reconhecer(paginas()),ocr:true};
  }finally{await tarefa.destroy()}
}
$('#co-pdf').addEventListener('change',async e=>{
  const ficheiro=e.target.files[0],m=$('#co-qr-msg'),campos=$('#co-form').elements;
  if(!ficheiro)return;
  // Uma nova leitura não pode deixar dados da factura anterior.
  campos.fornecedor.value='';campos.factura.value='';$('#co-qr').value='';
  try{
    if(ficheiro.size>10*1024*1024){m.textContent='O ficheiro tem mais de 10 MB.';return}
    e.target.disabled=true;m.textContent='A ler o ficheiro…';
    const avisarOcr=()=>{m.textContent='A reconhecer o texto da imagem. Pode demorar.'};
    let texto,ocr=true;
    if(ficheiro.type==='application/pdf'||/\.pdf$/i.test(ficheiro.name))({texto,ocr}=await textoDoPdf(new Uint8Array(await ficheiro.arrayBuffer()),avisarOcr));
    else{avisarOcr();texto=await reconhecer([await telaDaFoto(ficheiro)])}
    if(!texto.trim()){m.textContent='Não se conseguiu ler texto. Tente uma imagem mais nítida ou preencha à mão.';return}
    const r=lerTextoFactura(texto,FORN);
    if(r.fornecedor)campos.fornecedor.value=String(r.fornecedor.id);
    campos.factura.value=r.documento;
    const repetida=r.fornecedor&&r.documento&&COMPRAS.some(c=>c.fornecedor===r.fornecedor.nome&&c.factura===r.documento);
    m.textContent=[
      r.fornecedor?'Fornecedor: '+r.fornecedor.nome+'.':'Fornecedor não identificado: escolha-o ou registe o NIF em Fornecedores.',
      r.documento?'Factura '+r.documento+'.':(r.varios?'Há vários números de documento: escreva o certo.':'Número da factura não encontrado.'),
      r.documento.startsWith('NC ')?'Atenção: é uma nota de crédito, não uma compra.':'',
      r.data?'Primeira data lida: '+r.data+'.':'',
      repetida?'Atenção: já há compras registadas com esta factura.':'',
      ocr?'Lido por OCR: pode ter erros.':'',
      'Confira tudo e preencha produto, quantidade e custo.'
    ].filter(Boolean).join(' ');
  }catch(x){m.textContent='Não foi possível ler o ficheiro. '+msg(x)}
  finally{e.target.value='';e.target.disabled=false}
});
