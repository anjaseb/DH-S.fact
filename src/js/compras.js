// Passo 5: resumo do documento aberto, por WhatsApp (o contacto escolhe-se no WhatsApp).
$('#dd-whats').addEventListener('click',async()=>{
  if(!DOC)return;
  const r=DOC.resumo;
  const texto=[(NOME_TIPO[r.tipo]||r.tipo)+' '+r.documento_no,'Data: '+r.data_documento,
    'Total: '+kzc(r.total_cent),'Este resumo não substitui a factura.',
    ...DOC.linhas.map(l=>`${fmtQtd(l.quantidade_milesimos)} x ${l.descricao}`)].join('\n');
  try{await inv('abrir_whatsapp',{texto})}catch(x){alert(msg(x))}
});

// Passo 4: compras (só o administrador).
let COMPRAS=[]; // FORN é declarado em fornecedores.js
// QR da AGT: .../consultar-fe?emissor=NIF&document=NUMERO
function lerQrAgt(texto){
  try{
    const u=new URL(texto.trim()),nif=(u.searchParams.get('emissor')||'').trim(),doc=(u.searchParams.get('document')||'').trim();
    return u.hostname==='quiosqueagt.minfin.gov.ao'&&nif&&doc?{nif,doc}:null;
  }catch(x){return null}
}
function aplicarQr(){
  const campo=$('#co-qr'),m=$('#co-qr-msg');
  if(!campo.value.trim()){m.textContent='';return}
  const q=lerQrAgt(campo.value),e=$('#co-form').elements;
  if(!q){m.textContent='Não é um QR de factura da AGT.';return}
  const f=FORN.find(x=>x.activo&&x.nif.toLowerCase()===q.nif.toLowerCase());
  e.fornecedor.value=f?String(f.id):'';
  e.factura.value=q.doc;
  if(!f){m.textContent='Factura '+q.doc+'. Não há fornecedor activo com o NIF '+q.nif+': registe-o em Fornecedores.';return}
  const repetida=COMPRAS.some(c=>c.fornecedor===f.nome&&c.factura===q.doc);
  m.textContent='Factura '+q.doc+' de '+f.nome+'.'+(repetida?' Atenção: já há compras registadas com esta factura.':'');
}
$('#co-qr').addEventListener('input',aplicarQr);
// O leitor termina com Enter: não pode submeter o formulário.
$('#co-qr').addEventListener('keydown',e=>{if(e.key==='Enter'){e.preventDefault();aplicarQr()}});
async function carregarCompras(){
  if(!(S&&S.papel==='admin'&&TAURI))return;
  try{
    const [f,a,c]=await Promise.all([inv('listar_fornecedores'),inv('listar_artigos',{pesquisa:null,soActivos:true}),inv('listar_compras')]);
    FORN=f;COMPRAS=c;
    const op=(l,t)=>'<option value="">Escolher…</option>'+l.map(x=>`<option value="${x.id}">${esc(t(x))}</option>`).join('');
    const e=$('#co-form').elements;
    e.fornecedor.innerHTML=op(f.filter(x=>x.activo),x=>x.nome);
    e.artigo.innerHTML=op(a.filter(x=>x.tipo==='produto'),x=>x.codigo+' · '+x.descricao);
    $('#t-comp').innerHTML=c.map(x=>`<tr><td>${esc(x.data)}</td><td>${esc(x.fornecedor)}</td><td>${esc(x.artigo)}</td><td>${esc(x.factura)}</td><td class="r">${fmtQtd(x.quantidade_milesimos)}</td><td class="r">${kzc(x.custo_unit_cent)}</td><td class="r"><button class="lnk2" data-id="${x.id}">Anular</button></td></tr>`).join('');
  }catch(x){aviso(msg(x))}
}
addEventListener('hashchange',()=>{if(location.hash==='#compras'){$('#co-form').reset();$('#co-qr-msg').textContent='';carregarCompras()}});
$('#co-form').addEventListener('submit',async e=>{
  e.preventDefault();const f=e.target,d=Object.fromEntries(new FormData(f)),q=toMilli(d.qtd),p=toCent(d.custo),b=f.querySelector('button');
  if(!d.fornecedor||!d.artigo||!(q>0)||!d.custo.trim()||isNaN(p))return aviso('Indique fornecedor, produto, quantidade e custo.');
  b.disabled=true;
  try{await inv('registar_compra',{dados:{fornecedor_id:+d.fornecedor,artigo_id:+d.artigo,factura:d.factura,quantidade_milesimos:q,custo_unit_cent:p}});f.reset();$('#co-qr-msg').textContent='';aviso('Compra registada.');await carregarCompras()}catch(x){aviso(msg(x))}
  b.disabled=false;
});
$('#t-comp').addEventListener('click',e=>{
  const b=e.target.closest('button');if(!b)return;
  confirmar('Anular compra','A quantidade sai do stock e o registo é apagado. O preço de custo do artigo não muda.','Anular compra',async()=>{await inv('anular_compra',{id:+b.dataset.id});await carregarCompras()});
});
