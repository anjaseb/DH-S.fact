'use strict';
// Armazéns: saldos por local e transferências.
async function carregarArmazens(){
  const d=await inv('listar_armazens');
  const locais=[{id:0,nome:'Loja'},...d.armazens],nome=new Map(locais.map(l=>[l.id,l.nome]));
  const opcoes=(sel,itens)=>{const v=$(sel).value;$(sel).replaceChildren(...itens.map(i=>new Option(i[1],i[0])));if(itens.some(i=>String(i[0])===v))$(sel).value=v};
  opcoes('#arm-de',locais.map(l=>[l.id,l.nome]));
  opcoes('#arm-para',locais.map(l=>[l.id,l.nome]));
  opcoes('#arm-art',d.saldos.filter(s=>s.armazem_id===0).map(s=>[s.artigo_id,s.artigo]));
  $('#arm-lista').innerHTML=d.saldos.map(s=>`<tr><td>${esc(s.artigo)}</td><td>${esc(nome.get(s.armazem_id)||'')}</td><td class="r">${fmtQtd(s.quantidade_milesimos)}</td></tr>`).join('');
}
async function accaoArmazem(f){
  try{await f();await carregarArmazens()}catch(x){$('#arm-nota').textContent=msg(x)}
}
$('#armazens').addEventListener('click',async()=>{
  if(!TAURI||!S)return;
  try{$('#arm-nota').textContent='';await carregarArmazens();$('#d-arm').showModal()}catch(x){aviso(msg(x))}
});
$('#arm-criar').addEventListener('click',()=>accaoArmazem(async()=>{
  await inv('criar_armazem',{nome:$('#arm-nome').value});$('#arm-nome').value='';$('#arm-nota').textContent='Armazém criado.';
}));
$('#arm-transferir').addEventListener('click',()=>accaoArmazem(async()=>{
  const q=toMilli($('#arm-qtd').value);
  if(isNaN(q)||q<=0)throw new Error('Indique uma quantidade válida.');
  await inv('transferir_stock',{artigo:Number($('#arm-art').value),de:Number($('#arm-de').value),para:Number($('#arm-para').value),quantidade:q});
  $('#arm-qtd').value='';$('#arm-nota').textContent='Transferência registada.';
}));
