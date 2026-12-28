// Passo 5 (parte): pró-forma. Só se imprime: não grava, não numera e não vai para a AGT.
let PF=null;
function desenharProforma(){
  if(PF.guia)return desenharGuia();
  const t=formato(),p=PF,e=p.empresa,est=!FOLHAS[t];
  $('#folha').className=est?'folha talao t'+t:'folha '+t;
  const emp=`<b>${esc(e.nome)}</b><br>NIF ${esc(e.nif)}${e.morada?'<br>'+esc(e.morada):''}${e.telefone?'<br>Tel. '+esc(e.telefone):''}`;
  const cab=`<b>FACTURA PRÓ-FORMA</b><br>Data: ${esc(p.data)}<br>Cliente: ${esc(p.cliente)}`;
  const taxa=bp=>bp===0?'Isento':pct(bp);
  const linhas=est
    ?p.linhas.map(l=>`<div>${esc(l.d)}</div>`+par(`${fmtQtd(l.q)} x ${kzc(l.p)} (${taxa(l.bp)})`,kzc(l.base))).join('')
    :'<table><thead><tr><th>Descrição</th><th class="r">Qtd.</th><th class="r">Preço unit.</th><th class="r">IVA</th><th class="r">Total s/ IVA</th></tr></thead><tbody>'+p.linhas.map(l=>`<tr><td>${esc(l.d)}</td><td class="r">${fmtQtd(l.q)}</td><td class="r">${kzc(l.p)}</td><td class="r">${taxa(l.bp)}</td><td class="r">${kzc(l.base)}</td></tr>`).join('')+'</tbody></table>';
  $('#folha').innerHTML=(est?`<div class="c">${logoHtml(p.logo)}${emp}</div><hr><div class="c">${cab}</div><hr>`:`<div class="cab"><div class="emp"><div class="lg">${logoHtml(p.logo)}</div><div>${emp}</div></div><div class="tipo">${cab}</div></div>`)
    +linhas+(est?'<hr>':'')
    +`<div class="tot"><span>Sem IVA: ${kzc(p.sub)}</span> <span>IVA: ${kzc(p.iva)}</span> <span>Total: ${kzc(p.sub+p.iva)}</span></div>`
    +'<p class="aviso">Este documento não serve de factura.</p>';
}
$('#proforma').addEventListener('click',async()=>{
  const linhas=[];let sub=0,iva=0,ok=true;
  $$('#lines tr').forEach(tr=>{
    const id=tr.querySelector('.l-art').value;
    if(!id)return;
    const a=ART.find(x=>String(x.id)===id),r=calcLinha(tr);
    if(!a||!r){ok=false;return}
    linhas.push({d:a.descricao,q:r.q,p:a.preco_centimos,bp:a.taxa_iva_bp,base:r.base});sub+=r.base;iva+=r.i;
  });
  if(!ok||!linhas.length){alert('Escolha pelo menos um artigo, com quantidade válida.');return}
  let empresa,logo=null;
  try{empresa=await inv('obter_empresa')}catch(x){alert(msg(x));return}
  try{logo=await inv('obter_logo')}catch(x){}
  FOLHA=null;
  PF={empresa,logo,linhas,sub,iva,data:dataPT($('#n-data').value),cliente:$('#n-cli').selectedOptions[0].textContent};
  desenharProforma();$('#pre').hidden=false;
});
$('#pre-formato').addEventListener('change',()=>{if(!FOLHA&&PF)desenharProforma()});
$('#pre-fechar').addEventListener('click',()=>{PF=null});
