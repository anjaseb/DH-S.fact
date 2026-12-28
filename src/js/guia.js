// Passo 5: guia de transporte para acompanhar a mercadoria. Só se imprime: não grava, não numera e não vai para a AGT.
let GUIA_LINHAS=[];
function desenharGuia(){
  const t=formato(),p=PF,e=p.empresa,g=p.guia,est=!FOLHAS[t];
  $('#folha').className=est?'folha talao t'+t:'folha '+t;
  const emp=`<b>${esc(e.nome)}</b><br>NIF ${esc(e.nif)}${e.morada?'<br>'+esc(e.morada):''}${e.telefone?'<br>Tel. '+esc(e.telefone):''}`;
  const cab=`<b>GUIA DE TRANSPORTE</b><br>Data e hora: ${esc(p.data)}<br>Cliente: ${esc(p.cliente)}`;
  const dados=`<p>Local de carga: ${esc(g.carga)}<br>Local de descarga: ${esc(g.descarga)}<br>Viatura (matrícula): ${esc(g.matricula)}</p>`;
  const linhas=p.linhas.map(l=>`<tr><td>${esc(l.d)}</td><td class="r">${fmtQtd(l.q)} ${esc(l.u)}</td></tr>`).join('');
  $('#folha').innerHTML=(est?`<div class="c">${logoHtml(p.logo)}${emp}</div><hr><div class="c">${cab}</div><hr>`:`<div class="cab"><div class="emp"><div class="lg">${logoHtml(p.logo)}</div><div>${emp}</div></div><div class="tipo">${cab}</div></div>`)
    +dados+`<table><thead><tr><th>Descrição</th><th class="r">Qtd.</th></tr></thead><tbody>${linhas}</tbody></table>`
    +'<p>Entregue por: ______________<br><br>Recebido por: ______________</p>'
    +'<p class="aviso">Documento sem valor fiscal. Não serve de factura.</p>';
}
$('#guia').addEventListener('click',()=>{
  GUIA_LINHAS=[];let ok=true;
  $$('#lines tr').forEach(tr=>{
    const id=tr.querySelector('.l-art').value;
    if(!id)return;
    const a=ART.find(x=>String(x.id)===id),r=calcLinha(tr);
    if(!a||!r){ok=false;return}
    if(a.tipo==='produto')GUIA_LINHAS.push({d:a.descricao,q:r.q,u:a.unidade});
  });
  if(!ok||!GUIA_LINHAS.length){alert('Escolha pelo menos um produto, com quantidade válida.');return}
  abrir('#d-guia');
});
ligar('#f-guia',async(d,f)=>{
  const empresa=await inv('obter_empresa');
  let logo=null;try{logo=await inv('obter_logo')}catch(x){}
  FOLHA=null;
  PF={empresa,logo,linhas:GUIA_LINHAS,guia:d,data:new Date().toLocaleString('pt-PT',{timeZone:'Africa/Luanda'}),cliente:$('#n-cli').selectedOptions[0].textContent};
  f.closest('dialog').close();desenharGuia();$('#pre').hidden=false;
});
