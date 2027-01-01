'use strict';
// Emparelhamento: o administrador mostra o QR e vê os aparelhos registados.
let relogioConvite=null;
$('#aparelhos').addEventListener('click',abrirAparelhos);
async function listarAparelhos(){
  const lista=await inv('listar_aparelhos');
  $('#apar-lista').replaceChildren(...(lista.length?lista.map(a=>{
    const p=document.createElement('p'),b=document.createElement('button');
    p.textContent=a.nome+(a.bloqueado?' (bloqueado) ':' ');
    b.type='button';b.className='btn';b.textContent=a.bloqueado?'Desbloquear':'Bloquear';
    b.onclick=async()=>{try{await inv('bloquear_aparelho',{id:a.id,bloqueado:!a.bloqueado});await listarAparelhos()}catch(x){aviso(msg(x))}};
    p.append(b);return p;
  }):[Object.assign(document.createElement('p'),{textContent:'Ainda não há aparelhos ligados.'})]));
  return lista.length;
}
function limparConvite(){$('#apar-texto').textContent='';clearInterval(relogioConvite);relogioConvite=null;$('#apar-qr').replaceChildren();$('#apar-nota').textContent=''}
async function abrirAparelhos(){
  try{limparConvite();await listarAparelhos();$('#d-apar').showModal()}catch(x){aviso(msg(x))}
}
function desenharQr(q){
  const ns='http://www.w3.org/2000/svg',s=document.createElementNS(ns,'svg'),n=q.largura+8;
  s.setAttribute('viewBox','0 0 '+n+' '+n);s.setAttribute('width','260');s.setAttribute('role','img');s.setAttribute('aria-label','Código QR de emparelhamento');
  let d='';
  for(let i=0;i<q.modulos.length;i++)if(q.modulos[i]==='1')d+='M'+(i%q.largura+4)+' '+(Math.floor(i/q.largura)+4)+'h1v1h-1z';
  const f=document.createElementNS(ns,'rect'),c=document.createElementNS(ns,'path');
  f.setAttribute('width',n);f.setAttribute('height',n);f.setAttribute('fill','#fff');c.setAttribute('d',d);c.setAttribute('fill','#000');
  s.append(f,c);return s;
}
$('#apar-novo').addEventListener('click',async()=>{
  try{
    limparConvite();
    const antes=await listarAparelhos();
    $('#apar-qr').replaceChildren(desenharQr(await inv('criar_convite')));
    const fim=Date.now()+300000;
    $('#apar-nota').textContent='Leia este código com o outro aparelho, na mesma rede. Válido por 5 minutos.';
    $('#apar-texto').textContent='Para outro PC, escreva nele: '+await inv('convite_texto');
    relogioConvite=setInterval(async()=>{
      try{
        if(await listarAparelhos()>antes){limparConvite();$('#apar-nota').textContent='Aparelho ligado.'}
        else if(Date.now()>fim){limparConvite();$('#apar-nota').textContent='O código expirou. Gere outro.'}
      }catch(x){limparConvite()}
    },2000);
  }catch(x){$('#apar-nota').textContent=msg(x)}
});
$('#d-apar').addEventListener('close',async()=>{limparConvite();try{await inv('cancelar_convite')}catch(x){}});

// Códigos lidos pelo telemóvel: entram no campo do código de barras, como os do leitor USB.
let aReceber=false;
setInterval(async()=>{
  const campo=$('#n-barras');
  // Só recebe com o ecrã de venda visível; até lá os códigos esperam no PC.
  if(!TAURI||!S||aReceber||!campo.offsetParent)return;
  aReceber=true;
  try{for(const c of await inv('codigos_lidos')){campo.value=c;campo.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true}))}}
  catch(x){}
  aReceber=false;
},700);

// No segundo PC: ligar ao principal.
$('#pc-ligar').addEventListener('click',async()=>{
  const m=$('#pc-nota');m.textContent='A ligar…';
  try{await inv('ligar_principal',{convite:$('#pc-convite').value,nome:$('#pc-nome').value});m.textContent='Ligado ao PC principal.'}
  catch(x){m.textContent=msg(x)}
});

// No segundo PC: ver os artigos do principal (só leitura).
$('#pc-artigos').addEventListener('click',async()=>{
  const m=$('#pc-nota'),l=$('#pc-lista');m.textContent='A ler…';l.replaceChildren();
  try{
    const v=await inv('artigos_principal');
    m.textContent=v.length+' artigo(s) no PC principal.';
    l.replaceChildren(...v.map(a=>{const p=document.createElement('p');p.textContent=a.codigo+' · '+a.descricao+' · '+(a.preco/100).toLocaleString('pt-PT')+' Kz'+(a.tipo==='produto'?' · stock '+a.stock/1000:'');return p}));
  }catch(x){m.textContent=msg(x)}
});

// No segundo PC: vender pelo principal. O mesmo pedido mantém o identificador até haver resposta.
let pedidoVenda='';
['pv-linhas','pv-forma'].forEach(id=>$('#'+id).addEventListener('input',()=>{pedidoVenda=''}));
$('#pv-vender').addEventListener('click',async()=>{
  const m=$('#pv-nota'),b=$('#pv-vender');
  const linhas=$('#pv-linhas').value.split('\n').map(l=>l.trim()).filter(Boolean).map(l=>{
    const [codigo,q='1']=l.split(/\s+/);
    return {codigo,quantidade_milesimos:Math.round(Number(q.replace(',','.'))*1000)};
  });
  if(!linhas.length||linhas.some(l=>!(l.quantidade_milesimos>0))){m.textContent='Escreva um artigo por linha: código e quantidade.';return}
  pedidoVenda=pedidoVenda||crypto.randomUUID();
  b.disabled=true;m.textContent='A emitir…';
  try{
    const r=await inv('venda_principal',{venda:{pedido:pedidoVenda,utilizador:$('#pv-user').value,senha:$('#pv-senha').value,forma:$('#pv-forma').value,linhas}});
    m.textContent='Emitida '+r.documento_no+' · '+(r.total_cent/100).toLocaleString('pt-PT')+' Kz';
    pedidoVenda='';$('#pv-linhas').value='';
  }catch(x){m.textContent=msg(x)}
  b.disabled=false;
});
