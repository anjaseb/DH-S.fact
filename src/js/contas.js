// Passo 5: contas a pagar (só o administrador).
async function carregarContas(){
  if(!(S&&S.papel==='admin'&&TAURI))return;
  try{
    const [f,c]=await Promise.all([inv('listar_fornecedores'),inv('listar_contas')]);
    $('#cp-form').elements.fornecedor.innerHTML='<option value="">Escolher…</option>'+f.filter(x=>x.activo).map(x=>`<option value="${x.id}">${esc(x.nome)}</option>`).join('');
    $('#t-contas').innerHTML=c.map(x=>`<tr><td>${dataPT(x.vence)}</td><td>${esc(x.fornecedor)}</td><td>${esc(x.descricao)}</td><td class="r">${kzc(x.valor_cent)}</td><td>${x.pago_em?'<span class="b ok">Pago '+dataPT(x.pago_em)+'</span>':`<span class="b ${x.atrasada?'bd':'wn'}">${x.atrasada?'Em atraso':'Por pagar'}</span>`}</td><td class="r">${x.pago_em?'':`<button class="lnk2" data-id="${x.id}" data-num="1">Pago em numerário</button> <button class="lnk2" data-id="${x.id}">Pago por outro meio</button>`}</td></tr>`).join('');
    $('#cp-total').textContent='Por pagar: '+kzc(c.filter(x=>!x.pago_em).reduce((s,x)=>s+x.valor_cent,0));
  }catch(x){aviso(msg(x))}
}
addEventListener('hashchange',()=>{if(location.hash==='#contas'){$('#cp-form').reset();carregarContas()}});
$('#cp-form').addEventListener('submit',async e=>{
  e.preventDefault();const f=e.target,d=Object.fromEntries(new FormData(f)),v=toCent(d.valor),b=f.querySelector('button');
  if(!d.fornecedor||!d.descricao.trim()||!(v>0)||!d.vence)return aviso('Preencha fornecedor, descrição, valor e vencimento.');
  b.disabled=true;
  try{await inv('registar_conta',{fornecedor:+d.fornecedor,descricao:d.descricao,valor:v,vence:d.vence});f.reset();aviso('Conta registada.');await carregarContas()}catch(x){aviso(msg(x))}
  b.disabled=false;
});
$('#t-contas').addEventListener('click',e=>{
  const b=e.target.closest('button');if(!b)return;
  const numerario=!!b.dataset.num;
  confirmar('Marcar como pago',numerario?'Paga em numerário: o valor sai da sua caixa. Não se pode desfazer.':'Paga por outro meio: não mexe na caixa. Não se pode desfazer.','Marcar como pago',async()=>{await inv('pagar_conta',{id:+b.dataset.id,numerario});await carregarContas()});
});
