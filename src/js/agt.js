'use strict';
// Passo 9: envio à AGT (ecrã Envios à AGT, definições da ligação, painel e indicador do topo).
// Usa o que dados.js define: $, $$, esc, inv, msg, aviso, abrir, ligar, confirmar, dataPT, poeBadge, liAtencao, TAURI, S.
// Todo o texto vindo da base de dados ou da AGT é escapado antes de ser mostrado.

const NOMES_ESTADO={pendente:'Por enviar',enviado:'Enviado',validado:'Validado',rejeitado:'Rejeitado'};
const CLASSE_ESTADO={pendente:'wn',enviado:'wn',validado:'ok',rejeitado:'bd'};
const INTERVALO_AUTO=120000; // envio automático: de 2 em 2 minutos
let AGT_AUTO=false,T_AGT=null;

// ---------------------------------------------------------------- pequenos auxiliares (testáveis)
function badgeEnvio(estado){
  const e=NOMES_ESTADO[estado]?estado:'pendente';
  return `<span class="b ${CLASSE_ESTADO[e]}">${NOMES_ESTADO[e]}</span>`;
}
function textoAmbiente(a){return a==='producao'?'produção':a==='homologacao'?'homologação':''}
function textoIndicador(e){
  if(!e||!e.pronto)return{texto:'Sem ligação à AGT',titulo:'A ligação à AGT está por configurar (Definições)',ligado:false};
  return{texto:'AGT configurada ('+textoAmbiente(e.ambiente)+')',titulo:'Envio configurado para '+e.url,ligado:true};
}
function textoResumoEnvio(r,e){
  const p=[];
  if(r.enviados)p.push(r.enviados+(r.enviados===1?' enviado':' enviados'));
  if(r.rejeitados)p.push(r.rejeitados+(r.rejeitados===1?' rejeitado':' rejeitados'));
  if(r.por_repetir)p.push(r.por_repetir+(r.por_repetir===1?' fica para repetir':' ficam para repetir'));
  if(e){
    if(e.validados)p.push(e.validados+(e.validados===1?' validado':' validados'));
    if(e.rejeitados)p.push(e.rejeitados+(e.rejeitados===1?' rejeitado depois de enviado':' rejeitados depois de enviados'));
  }
  return p.length?p.join(', ')+'.':'Não havia nada por enviar.';
}

// ---------------------------------------------------------------- estado e indicador
async function estadoAgt(){try{return await inv('estado_agt')}catch(x){return null}}
async function actualizarIndicador(e){
  if(!TAURI)return;
  if(e===undefined)e=await estadoAgt();
  AGT_AUTO=!!(e&&e.pronto&&e.automatico);
  const t=textoIndicador(e),b=$('#sync');
  b.classList.toggle('off',!t.ligado);b.lastChild.textContent=t.texto;b.title=t.titulo;
  b.onclick=()=>{location.hash='#agt'};
}
// documento -> estado do envio, para o painel
async function mapaEstadosAgt(){
  const m={};
  try{(await inv('listar_envios',{estadoEnvio:null})).forEach(x=>{m[x.documento_no]=x.estado})}catch(x){}
  return m;
}
async function avisosEnvio(){
  const e=await estadoAgt(),av=[];
  if(!e)return av;
  if(!e.pronto){
    if(e.pendentes+e.rejeitados>0)av.push(liAtencao('Documentos por enviar à AGT',e.problemas[0]+' Os documentos ficam guardados e seguem quando o envio estiver configurado.','wn'));
  }else{
    if(e.atrasados)av.push(liAtencao(e.atrasados+(e.atrasados===1?' documento por enviar há mais de 24 horas':' documentos por enviar há mais de 24 horas'),'A AGT considera válidos, mas com penalização, os documentos enviados com mais de 24 horas de atraso. Envie-os já.','bd'));
    if(e.rejeitados)av.push(liAtencao(e.rejeitados+(e.rejeitados===1?' documento rejeitado pela AGT':' documentos rejeitados pela AGT'),'Veja o motivo em Envios à AGT.','bd'));
    if(e.pendentes)av.push(liAtencao(e.pendentes+(e.pendentes===1?' documento por enviar à AGT':' documentos por enviar à AGT'),e.automatico?'Seguem no próximo envio automático.':'Carregue em Enviar agora em Envios à AGT.','wn'));
  }
  return av;
}

// ---------------------------------------------------------------- ecrã Envios à AGT
let ENVIOS=[];
function msgAgt(tipo,t){
  const er=$('#agt-err'),ok=$('#agt-ok');er.hidden=true;ok.hidden=true;
  if(t){const e=tipo==='ok'?ok:er;e.textContent=t;e.hidden=false}
}
function linhaEnvio(x){
  const quando=x.actualizado_em?x.actualizado_em.slice(0,16).replace('T',' '):'';
  const acao=x.estado==='rejeitado'?`<button class="btn" data-retry="${x.id}">Tentar de novo</button>${x.tipo==='documento'&&!x.documento_no.startsWith('NC')?` <button class="btn" data-corrigir="${esc(x.documento_no)}">Corrigir</button>`:''}`:'';
  const nota=x.mensagem?`<p>${esc(x.mensagem)}</p>`:'';
  return `<li><span><strong>${esc(x.documento_no)}</strong> ${badgeEnvio(x.estado)}</span><p>${esc(x.cliente_nome)} · ${dataPT(x.data_documento)}${x.tentativas?' · '+x.tentativas+(x.tentativas===1?' tentativa':' tentativas'):''}${quando?' · '+esc(quando)+' UTC':''}</p>${nota}${acao}</li>`;
}
async function carregarEnviosAgt(){
  if(!TAURI)return;
  const e=await estadoAgt();
  await actualizarIndicador(e);
  msgAgt();
  $('#agt-reenviar').disabled=!(e&&e.pronto);
  $('#agt-reenviar').title=e&&e.pronto?'':'Falta configurar a ligação à AGT (Definições).';
  if(e){
    $('#agt-ligacao').textContent=e.pronto
      ?'Envio configurado para '+textoAmbiente(e.ambiente)+(e.automatico?', automático.':', só quando carregar em Enviar agora.')
      :'O envio ainda não está configurado. Os documentos ficam guardados e seguem quando estiver.';
    $('#agt-problemas').innerHTML=e.problemas.map(p=>`<li><p>${esc(p)}</p></li>`).join('');
    $('#agt-sub').textContent=e.pendentes+e.enviados+e.validados+e.rejeitados===0
      ?'Ainda não há documentos emitidos.'
      :e.pendentes+' por enviar · '+e.enviados+' enviados · '+e.validados+' validados · '+e.rejeitados+' rejeitados.';
    poeBadge(e.pendentes+e.rejeitados);
  }
  try{ENVIOS=await inv('listar_envios',{estadoEnvio:null})}catch(x){ENVIOS=[]}
  $('#q-agt').innerHTML=ENVIOS.length?ENVIOS.slice(0,60).map(linhaEnvio).join('')+(ENVIOS.length>60?`<li><p>E mais ${ENVIOS.length-60} envios.</p></li>`:''):'<li><p>Não há documentos emitidos.</p></li>';
}
$('#q-agt').addEventListener('click',async ev=>{
  const c=ev.target.closest('[data-corrigir]');
  if(c){
    const no=c.dataset.corrigir;
    try{
      const d=(await inv('listar_documentos',{pesquisa:no,tipo:null})).find(x=>x.documento_no===no);
      if(!d)throw new Error('Documento não encontrado.');
      COPIA=await inv('obter_documento',{id:d.id});A_CORRIGIR=no;location.hash='#nova';
    }catch(x){msgAgt('err',msg(x))}
    return;
  }
  const b=ev.target.closest('[data-retry]');if(!b)return;
  try{await inv('tentar_de_novo',{id:+b.dataset.retry});await carregarEnviosAgt()}catch(x){msgAgt('err',msg(x))}
});

let A_ENVIAR=false;
async function enviarAgora(silencioso){
  if(A_ENVIAR)return;
  A_ENVIAR=true;
  const b=$('#agt-reenviar');
  if(!silencioso){b.disabled=true;msgAgt()}
  try{
    const r=await inv('enviar_pendentes');
    let es={validados:0,rejeitados:0};
    try{es=await inv('actualizar_estados')}catch(x){/* a consulta falhar não desfaz o envio */}
    if(!silencioso)msgAgt(r.por_repetir&&r.mensagem?'err':'ok',textoResumoEnvio(r,es)+(r.por_repetir&&r.mensagem?' '+r.mensagem:''));
  }catch(x){
    if(!silencioso)msgAgt('err',msg(x));
  }finally{
    A_ENVIAR=false;
    if(!silencioso)b.disabled=false;
  }
  const h=(location.hash||'#painel').slice(1);
  if(h==='agt')carregarEnviosAgt();else{const e=await estadoAgt();if(e)poeBadge(e.pendentes+e.rejeitados)}
}
$('#agt-reenviar').addEventListener('click',()=>enviarAgora(false));

// Depois de emitir um documento ou recibo, envia logo (se o envio automático estiver ligado).
function enviarAposEmitir(){if(AGT_AUTO&&S)setTimeout(()=>enviarAgora(true),1500)}

// Envio automático: de 2 em 2 minutos, se estiver configurado e ligado. Também corre ao entrar.
async function iniciarAgt(){
  const e=await estadoAgt();
  await actualizarIndicador(e);
  if(e)poeBadge(e.pendentes+e.rejeitados);
  if(!T_AGT){
    T_AGT=setInterval(()=>{if(AGT_AUTO&&S)enviarAgora(true)},INTERVALO_AUTO);
  }
  if(AGT_AUTO)enviarAgora(true);
}

// ---------------------------------------------------------------- Definições: ligação à AGT
function msgDefAgt(tipo,t){
  const f=$('#f-agt'),er=f.querySelector('.err'),ok=f.querySelector('.ok-msg');er.hidden=true;ok.hidden=true;
  if(t){const e=tipo==='ok'?ok:er;e.textContent=t;e.hidden=false}
}
function textoSoftware(e){
  if(!e||!e.software)return 'Assinatura do software: ainda não foi importada.';
  const s=e.software;
  return 'Assinatura do software: '+s.produto+' '+s.versao+', validação n.º '+s.validacao+'.';
}
// Endereço oficial do ambiente escolhido; troca o outro endereço oficial, mas nunca um endereço que a pessoa escreveu.
function enderecoDoAmbiente(ambiente,urlActual,e){
  if(!e)return urlActual;
  const oficial=ambiente==='producao'?e.base_producao:e.base_homologacao;
  const outro=ambiente==='producao'?e.base_homologacao:e.base_producao;
  return !urlActual||urlActual===outro?oficial:urlActual;
}
async function carregarDefinicoesAgt(){
  if(!TAURI)return;
  msgDefAgt();
  const e=await estadoAgt();if(!e)return;
  const f=$('#f-agt'),adm=S&&S.papel==='admin';
  f.elements.ambiente.value=e.ambiente||'homologacao';
  // Regra oficial: cada ambiente tem o seu endereço. Não se escreve à mão.
  f.elements.url.value=enderecoDoAmbiente(f.elements.ambiente.value,'',e);
  f.elements.url.closest('label').hidden=true;
  f.elements.automatico.value=e.automatico?'1':'0';
  f.elements.utilizador.value=e.utilizador||'';
  f.elements.senha.value='';f.elements.senha.placeholder=e.tem_senha?'(guardada)':'';
  $('#agt-soft-info').textContent=textoSoftware(e);
  ['ambiente','url','automatico','utilizador','senha'].forEach(k=>{f.elements[k].disabled=!adm});
  $('#agt-guardar').hidden=!adm;$('#agt-soft-abrir').hidden=!adm||e.software_embutido;
  $('#agt-soft-info').hidden=e.software_embutido;
}
ligar('#f-agt',async(d,f)=>{
  const of=await estadoAgt();
  if(of)d.url=enderecoDoAmbiente(d.ambiente,'',of);
  const gravar=async()=>{
    const e=await inv('guardar_ligacao_agt',{ambiente:d.ambiente,url:d.url,automatico:d.automatico==='1',utilizador:d.utilizador||'',senha:d.senha||null});
    f.elements.senha.value='';f.elements.senha.placeholder=e.tem_senha?'(guardada)':'';
    $('#agt-soft-info').textContent=textoSoftware(e);
    await actualizarIndicador(e);
    msgDefAgt('ok','Guardado.'+(e.pronto?'':' Ainda falta: '+e.problemas[0]));
  };
  if(d.ambiente==='producao'){
    confirmar('Ligar à produção','Em produção, os documentos enviados ficam registados na AGT e não se apagam. Use este ambiente só depois de a AGT validar o programa. Quer mesmo guardar?','Guardar',async()=>{try{await gravar()}catch(x){msgDefAgt('err',msg(x))}});
    return;
  }
  await gravar();
});
$('#agt-soft-abrir').addEventListener('click',()=>abrir('#d-soft'));
$('#soft-ficheiro').addEventListener('change',async ev=>{
  const f=ev.target.files[0];if(!f)return;
  const er=$('#f-soft .err');er.hidden=true;
  if(f.size>20000){er.textContent='O ficheiro é demasiado grande para ser a assinatura do software.';er.hidden=false;return}
  $('#f-soft').elements.conteudo.value=await f.text();
});
ligar('#f-soft',async(d,f)=>{
  const e=await inv('importar_software_agt',{conteudo:d.conteudo||''});
  f.closest('dialog').close();
  $('#agt-soft-info').textContent=textoSoftware(e);
  await actualizarIndicador(e);
  msgDefAgt('ok','Assinatura do software importada.');
});

$('#f-agt').addEventListener('change',async ev=>{
  const f=$('#f-agt');
  if(!ev.target||ev.target.name!=='ambiente')return;
  const e=await estadoAgt();
  f.elements.url.value=enderecoDoAmbiente(f.elements.ambiente.value,f.elements.url.value,e);
});

// ---------------------------------------------------------------- Definições: ver séries na AGT
$('#ser-ver').addEventListener('click',async()=>{
  const b=$('#ser-ver');b.disabled=true;
  try{
    const l=await inv('listar_series_agt');
    $('#t-ser-agt').innerHTML=l.length?l.map(s=>`<tr>${[s.codigo,s.tipo,s.ano,s.estado,s.criada_em,s.metodo].map(v=>`<td>${esc(v)}</td>`).join('')}</tr>`).join(''):'<tr><td colspan="6">A AGT não devolveu séries.</td></tr>';
    abrir('#d-series-ver');
  }catch(e){aviso(String(e&&e.message||e))}
  finally{b.disabled=false}
});

// ---------------------------------------------------------------- Definições: pedir série à AGT
$('#ser-agt').addEventListener('click',()=>{
  const f=abrir('#d-serie-agt');
  $('#sa-est').innerHTML=EST.filter(e=>e.activo).map(e=>`<option value="${e.id}">${esc(e.nome)}</option>`).join('');
  f.elements.ano.value=String(new Date().getFullYear());
});
ligar('#f-serie-agt',async(d,f)=>{
  const ano=parseInt(d.ano,10);
  if(!/^\d{4}$/.test(d.ano||'')||isNaN(ano))throw new Error('Ano inválido.');
  if(!(d.numero_estabelecimento||'').trim())throw new Error('Indique o número do estabelecimento na AGT.');
  const s=await inv('solicitar_serie_agt',{estabelecimentoId:+d.estabelecimento_id,tipoDocumento:d.tipo_documento,ano,numeroEstabelecimento:d.numero_estabelecimento,contingencia:!!f.elements.contingencia.checked});
  f.closest('dialog').close();
  await carregarBase();carregarDefinicoes();
  aviso('Série '+s.codigo+' criada pela AGT e registada.');
});
