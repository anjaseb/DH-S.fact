// Passo 7: lucro bruto por artigo (só o administrador).
async function carregarLucro(){
  if(!(S&&S.papel==='admin'&&TAURI))return;
  const e=$('#lu-form').elements;
  try{
    const l=await inv('relatorio_lucro',{inicio:e.inicio.value,fim:e.fim.value});
    const valor=v=>(v<0?'− ':'')+kzc(Math.abs(v));
    $('#t-lucro').innerHTML=l.map(x=>`<tr><td>${esc(x.artigo)}</td><td class="r">${valor(x.vendas_cent)}</td><td class="r">${valor(x.custo_cent)}</td><td class="r">${valor(x.vendas_cent-x.custo_cent)}</td></tr>`).join('');
    $('#lu-total').textContent='Lucro bruto no período (sem IVA): '+valor(l.reduce((s,x)=>s+x.vendas_cent-x.custo_cent,0));
  }catch(x){aviso(msg(x))}
}
addEventListener('hashchange',()=>{
  if(location.hash!=='#lucro')return;
  const e=$('#lu-form').elements;e.fim.value=hojeAO();e.inicio.value=e.fim.value.slice(0,8)+'01';carregarLucro();
});
$('#lu-form').addEventListener('submit',e=>{e.preventDefault();carregarLucro()});
