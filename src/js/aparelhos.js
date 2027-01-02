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
    const v=(await inv('artigos_principal')).artigos;
    m.textContent=v.length+' artigo(s) no PC principal.';
    l.replaceChildren(...v.map(a=>{const p=document.createElement('p');p.textContent=a.codigo+' · '+a.descricao+' · '+(a.preco/100).toLocaleString('pt-PT')+' Kz'+(a.tipo==='produto'?' · stock '+a.stock/1000:'');return p}));
  }catch(x){m.textContent=msg(x)}
});

// Caixa do segundo PC: vende pelo principal.
let CX_ART=[],CX=[],pedidoVenda='',voltarCaixa=false;
const cxKz=c=>(c/100).toLocaleString('pt-PT',{minimumFractionDigits:2,maximumFractionDigits:2})+' Kz';
const cxDesconto=()=>{const d=Math.round(Number($('#cx-desconto').value.replace(',','.'))*100);return d>0&&d<10000?d:0};
const cxVal=id=>$('#'+id).value.trim();
const CX_CLIENTE=['cx-nif','cx-cnome','cx-cmorada','cx-desconto','cx-gerente','cx-gsenha'];
// Mesmas regras do documento: linha truncada ao cêntimo, IVA da linha por excesso.
const cxTotal=()=>CX.reduce((t,l)=>{const preco=l.a.preco-Math.floor((l.a.preco*cxDesconto()+5000)/10000),v=Math.trunc(preco*l.q/1000);return t+v+Math.ceil(v*l.a.iva/10000)},0);
function cxEntregue(){
  const v=$('#cx-entregue').value.replace(/\s/g,'').replace(/\.(?=\d{3}(\D|$))/g,'').replace(',','.');
  return /^\d+(\.\d{1,2})?$/.test(v)?Math.round(v*100):null;
}
function cxTroco(){
  const e=cxEntregue();
  $('#cx-troco').textContent=e===null||!CX.length?'':e<cxTotal()?'Falta '+cxKz(cxTotal()-e):'Troco '+cxKz(e-cxTotal());
}
// Só uma venda alterada pede um identificador novo: reabrir a caixa não pode duplicar a factura.
function cxDesenhar(mudou=true){
  if(mudou)pedidoVenda='';
  $('#cx-lista').replaceChildren(...CX.map((l,i)=>{
    const p=document.createElement('p'),b=document.createElement('button');
    p.textContent=l.q/1000+' × '+l.a.descricao+' · '+cxKz(l.a.preco)+' ';
    b.type='button';b.className='btn';b.textContent='Tirar';b.onclick=()=>{CX.splice(i,1);cxDesenhar()};
    p.append(b);return p;
  }));
  $('#cx-total').textContent='Total '+cxKz(cxTotal());cxTroco();
}
async function cxArtigos(){
  const m=$('#cx-nota');m.textContent='A ler os artigos…';
  try{
    const r=await inv('artigos_principal');CX_ART=r.artigos;
    // Cada posto lembra-se da sua série.
    const s=$('#cx-serie');let g='';try{g=localStorage.getItem('cx-serie')||''}catch(e){}
    s.replaceChildren(...r.series.map(x=>new Option(x.codigo,x.id)));
    if(r.series.some(x=>String(x.id)===g))s.value=g;
    m.textContent=CX_ART.length+' artigo(s).';
  }catch(x){m.textContent=msg(x)}
}
const cxAbrir=async()=>{$('#d-apar').close();$('#d-caixa').showModal();cxDesenhar(false);await cxArtigos();cxRepor();$('#cx-codigo').focus()};
$('#pc-caixa').addEventListener('click',cxAbrir);
$('#pc-caixa-topo').addEventListener('click',cxAbrir);
$('#cx-fechar').addEventListener('click',()=>$('#d-caixa').close());
$('#cx-actualizar').addEventListener('click',cxArtigos);
// O leitor escreve o código e carrega em Enter. "3*código" junta três.
$('#cx-codigo').addEventListener('keydown',e=>{
  if(e.key!=='Enter')return;
  e.preventDefault();
  const t=e.target.value.trim(),p=t.match(/^(\d+(?:[.,]\d{1,3})?)\*(.+)$/);
  e.target.value='';
  if(!t)return;
  const q=p?Math.round(Number(p[1].replace(',','.'))*1000):1000,c=(p?p[2]:t).trim().toLowerCase();
  const a=CX_ART.find(x=>x.codigo.trim().toLowerCase()===c);
  if(!a||!(q>0)){$('#cx-nota').textContent='Não há artigo com o código '+c+'.';return}
  const l=CX.find(x=>x.a.codigo===a.codigo);
  if(l)l.q+=q;else CX.push({a,q});
  $('#cx-nota').textContent=a.descricao;cxDesenhar();
});
$('#cx-entregue').addEventListener('input',cxTroco);
$('#cx-forma').addEventListener('change',()=>{pedidoVenda=''});
$('#cx-vender').addEventListener('click',async()=>{
  const m=$('#cx-nota'),b=$('#cx-vender'),forma=$('#cx-forma').value,entregue=forma==='NU'?cxEntregue():null;
  if(!CX.length){m.textContent='Junte pelo menos um artigo.';return}
  if(entregue!==null&&entregue<cxTotal()){m.textContent='O valor entregue não chega.';return}
  pedidoVenda=pedidoVenda||crypto.randomUUID();
  guardar('cx-pendente',{pedido:pedidoVenda,forma,serie:$('#cx-serie').value,linhas:CX.map(l=>[l.a.codigo,l.q]),campos:['cx-nif','cx-cnome','cx-cmorada','cx-desconto'].map(id=>[id,cxVal(id)])});
  b.disabled=true;m.textContent='A emitir…';
  try{
    const r=await inv('venda_principal',{venda:{pedido:pedidoVenda,utilizador:$('#cx-user').value,senha:$('#cx-senha').value,forma,serie_id:Number($('#cx-serie').value)||null,desconto_bp:cxDesconto(),gerente:cxVal('cx-gerente'),gerente_senha:$('#cx-gsenha').value,cliente_nif:cxVal('cx-nif'),cliente_nome:cxVal('cx-cnome'),cliente_morada:cxVal('cx-cmorada'),linhas:CX.map(l=>({codigo:l.a.codigo,quantidade_milesimos:l.q}))}});
    guardar('cx-pendente',null);
    CX=[];$('#cx-entregue').value='';CX_CLIENTE.forEach(id=>{$('#'+id).value=''});cxDesenhar();
    m.textContent='Emitida '+r.documento_no+' · '+cxKz(r.total_cent)+(entregue!==null?' · Troco '+cxKz(entregue-r.total_cent):'');
    if(r.folha){
      TROCO=entregue!==null?{doc:r.documento_no,entregue}:null;
      if($('#pre-formato').value!=='58')$('#pre-formato').value='80';
      FOLHA=r.folha;desenharFolha();$('#d-caixa').close();$('#pre').hidden=false;voltarCaixa=true;
    }else m.textContent+=' (sem talão: imprima no PC principal)';
  }catch(x){m.textContent=msg(x)}
  b.disabled=false;
});
$('#pre-fechar').addEventListener('click',()=>{if(voltarCaixa){voltarCaixa=false;$('#d-caixa').showModal();$('#cx-codigo').focus()}});
CX_CLIENTE.forEach(id=>$('#'+id).addEventListener('input',()=>{cxDesenhar()}));
$('#cx-serie').addEventListener('change',e=>{pedidoVenda='';try{localStorage.setItem('cx-serie',e.target.value)}catch(x){}});
// Fecho do caixa deste utilizador: primeiro conta, só depois vê o esperado.
$('#cx-fecho').addEventListener('click',async()=>{
  const m=$('#cx-nota'),v=$('#cx-contado').value.replace(/\s/g,'').replace(',','.');
  if(!/^\d+(\.\d{1,2})?$/.test(v)){m.textContent='Escreva o dinheiro contado na gaveta.';return}
  try{
    const r=await inv('venda_principal',{venda:{accao:'fecho',utilizador:$('#cx-user').value,senha:$('#cx-senha').value,contado:Math.round(v*100)}});
    m.textContent='Caixa fechado. Esperado '+cxKz(r.esperado)+' · Contado '+cxKz(r.contado)+' · Diferença '+cxKz(r.contado-r.esperado);
    $('#cx-contado').value='';
  }catch(x){m.textContent=msg(x)}
});
let pedidoDev='';
['cx-dev-doc','cx-dev-linhas'].forEach(id=>$('#'+id).addEventListener('input',()=>{pedidoDev=''}));
$('#cx-devolver').addEventListener('click',async()=>{
  const m=$('#cx-nota'),b=$('#cx-devolver'),doc=cxVal('cx-dev-doc'),motivo=cxVal('cx-dev-motivo');
  if(!doc||!motivo){m.textContent='Escreva o número da factura e o motivo.';return}
  const linhas=$('#cx-dev-linhas').value.split('\n').map(l=>l.trim()).filter(Boolean).map(l=>{
    const [codigo,q='1']=l.split(/\s+/);
    return {codigo,quantidade_milesimos:Math.round(Number(q.replace(',','.'))*1000)};
  });
  if(linhas.some(l=>!(l.quantidade_milesimos>0))){m.textContent='Quantidade a devolver inválida.';return}
  pedidoDev=pedidoDev||crypto.randomUUID();
  guardar('cx-dev',{pedido:pedidoDev,campos:['cx-dev-doc','cx-dev-motivo','cx-dev-linhas'].map(id=>[id,$('#'+id).value])});
  b.disabled=true;
  try{
    const r=await inv('venda_principal',{venda:{accao:'devolver',pedido:pedidoDev,linhas,utilizador:$('#cx-user').value,senha:$('#cx-senha').value,gerente:cxVal('cx-gerente'),gerente_senha:$('#cx-gsenha').value,documento:doc,motivo}});
    m.textContent='Emitida '+r.documento_no+' · '+cxKz(r.total_cent);
    guardar('cx-dev',null);pedidoDev='';$('#cx-dev-linhas').value='';$('#cx-dev-doc').value='';$('#cx-dev-motivo').value='';$('#cx-gsenha').value='';
    if(r.folha){TROCO=null;if($('#pre-formato').value!=='58')$('#pre-formato').value='80';FOLHA=r.folha;desenharFolha();$('#d-caixa').close();$('#pre').hidden=false;voltarCaixa=true}
  }catch(x){m.textContent=msg(x)}
  b.disabled=false;
});
function guardar(k,v){try{v?localStorage.setItem(k,JSON.stringify(v)):localStorage.removeItem(k)}catch(e){}}
function ler(k){try{return JSON.parse(localStorage.getItem(k))}catch(e){return null}}
// Repõe o que ficou sem resposta, com o mesmo identificador: repetir não duplica o documento.
function cxRepor(){
  const v=ler('cx-pendente'),d=ler('cx-dev');
  if(v&&!CX.length&&CX_ART.length){
    const linhas=v.linhas.map(([c,q])=>({a:CX_ART.find(a=>a.codigo===c),q}));
    if(linhas.every(l=>l.a)){
      CX=linhas;v.campos.forEach(([id,x])=>{$('#'+id).value=x});$('#cx-forma').value=v.forma;$('#cx-serie').value=v.serie;
      pedidoVenda=v.pedido;cxDesenhar(false);
      $('#cx-nota').textContent='Venda por confirmar: escreva a senha e carregue em Emitir sem alterar nada.';
    }
  }
  if(d){
    d.campos.forEach(([id,x])=>{$('#'+id).value=x});pedidoDev=d.pedido;
    $('#cx-nota').textContent='Devolução por confirmar: abra «Devolução» e emita sem alterar nada.';
  }
}
