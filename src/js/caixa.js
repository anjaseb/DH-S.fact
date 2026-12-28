// Passo 5: entradas e saídas de caixa do dia.
async function carregarCaixa(){
  if(!(S&&TAURI))return;
  try{
    const m=await inv('listar_caixa');
    $('#t-caixa').innerHTML=m.map(x=>`<tr><td>${esc(x.hora)}</td><td>${esc(x.utilizador)}</td><td>${esc(x.descricao)}</td><td class="r">${x.valor_cent<0?'− ':''}${kzc(Math.abs(x.valor_cent))}</td></tr>`).join('');
    const t=m.reduce((s,x)=>s+x.valor_cent,0);
    $('#cx-saldo').textContent='Numerário de hoje (vendas e movimentos): '+(t<0?'− ':'')+kzc(Math.abs(t));
    $('#t-fecho').innerHTML=(await inv('listar_fechos')).map(x=>{
      const d=x.contado_cent-x.esperado_cent;
      return `<tr><td>${esc(x.momento)}</td><td>${esc(x.utilizador)}</td><td class="r">${kzc(x.esperado_cent)}</td><td class="r">${kzc(x.contado_cent)}</td><td class="r">${d?(d<0?'Falta ':'Sobra ')+kzc(Math.abs(d)):'Certo'}</td></tr>`}).join('');
  }catch(x){aviso(msg(x))}
}
addEventListener('hashchange',()=>{if(location.hash==='#caixa'){$('#cx-form').reset();$('#fc-form').reset();carregarCaixa()}});
$('#cx-form').addEventListener('submit',async e=>{
  e.preventDefault();const f=e.target,d=Object.fromEntries(new FormData(f)),v=toCent(d.valor),b=f.querySelector('button');
  if(!d.descricao.trim()||!(v>0))return aviso('Indique o valor e o motivo.');
  b.disabled=true;
  try{await inv('registar_caixa',{descricao:d.descricao,valor:d.tipo==='saida'?-v:v});f.reset();aviso('Movimento registado.');await carregarCaixa()}catch(x){aviso(msg(x))}
  b.disabled=false;
});
$('#fc-form').addEventListener('submit',async e=>{
  e.preventDefault();const f=e.target,t=f.elements.contado.value,v=toCent(t),b=f.querySelector('button');
  if(!t.trim()||!(v>=0))return aviso('Indique o dinheiro contado.');
  b.disabled=true;
  try{await inv('fechar_caixa',{contado:v});f.reset();aviso('Fecho registado.');await carregarCaixa()}catch(x){aviso(msg(x))}
  b.disabled=false;
});
