'use strict';
// Planos: abre o site de pagamento dentro do programa (domínio definido em ferramentas/definir-dominio.mjs).
// O NIF vai no endereço (?nif=) para o site o preencher; o site não deve confiar nele sem confirmar o pagamento.
let esperaSite;
addEventListener('message',e=>{
  const site=$('#planos-site');
  if(e.source!==site.contentWindow||e.origin!==window.DOMINIO||e.data!=='planos-pronto')return;
  clearTimeout(esperaSite);$('#planos-aviso').hidden=true;site.hidden=false;
});
document.addEventListener('contextmenu',e=>{if(location.hash==='#planos')e.preventDefault()});
async function abrirPlanos(recarregar){
  if(location.hash!=='#planos'||!S||S.papel!=='admin')return;
  const site=$('#planos-site'),nota=$('#planos-aviso');
  const falha=!window.DOMINIO?'O site de planos ainda não está configurado nesta versão.'
    :!navigator.onLine?'Sem ligação à internet. Ligue-se e carregue em Recarregar.':'';
  nota.textContent=falha;nota.hidden=!falha;
  if(falha){site.hidden=true;clearTimeout(esperaSite)}
  let nif='';
  try{if(TAURI)nif=(await inv('obter_empresa')).nif||''}catch(x){}
  verPlano(nif);
  if(falha){site.removeAttribute('src');return}
  const url=window.DOMINIO+'/planos'+(nif?'?nif='+encodeURIComponent(nif):'');
  // Sem recarregar ao voltar ao ecrã, para não perder o que o cliente já preencheu.
  if(recarregar||site.hidden||site.getAttribute('src')!==url){
    site.hidden=true;nota.textContent='A abrir os planos…';nota.hidden=false;
    clearTimeout(esperaSite);
    esperaSite=setTimeout(()=>{site.removeAttribute('src');nota.textContent='Não foi possível abrir os planos. Tente mais tarde e carregue em Recarregar.'},15000);
    site.setAttribute('src',url);
  }
}
// Activação: pergunta ao servidor pelo NIF e guarda a resposta neste computador, para se ver sem internet.
function lerGuardado(nif){
  try{
    const l=JSON.parse(localStorage.getItem('licenca'));
    const hoje=new Date().toLocaleDateString('sv');
    return l&&l.nif===nif&&l.fim>hoje?l:null;
  }catch(x){return null}
}
function guardar(l){
  try{l?localStorage.setItem('licenca',JSON.stringify(l)):localStorage.removeItem('licenca')}catch(x){}
}
const textoPlano=l=>`Plano activo: ${l.plano==='anual'?'anual':'6 meses'} · válido até ${l.fim.split('-').reverse().join('/')}`;
async function consultarPlano(nif){
  const c=window.LICENCAS;
  if(!c||!c.url)throw 0;
  const r=await fetch(c.url+'/rest/v1/rpc/estado_licenca',{method:'POST',
    headers:{apikey:c.chave,'Content-Type':'application/json'},body:JSON.stringify({p_nif:nif})});
  if(!r.ok)throw 0;
  const l=(await r.json())[0];
  guardar(l&&{nif,...l});
  return l;
}
// Aviso de suspensão, para todos os utilizadores.
async function avisarSuspensao(){
  const e=$('#suspensao');e.hidden=true;
  if(!TAURI||!S)return;
  let s=null;
  try{s=await inv('estado_suspensao')}catch(x){return}
  if(!s)return;
  const [data,activa]=s,d=data.split('-').reverse().join('/');
  e.textContent=(activa?`A emissão de documentos está suspensa desde ${d}. Pode consultar, imprimir e exportar o SAF-T.`:`A emissão de documentos será suspensa em ${d}.`)
    +' Contacte o produtor: 931 052 964 / 931 580 232 · empresa.domingosshumba@gmail.com';
  e.hidden=false;
}
// Aviso no Painel, só ao administrador, quando faltam 30 dias ou menos. Sem internet usa o plano guardado.
async function avisarPlano(){
  const e=$('#plano-fim');e.hidden=true;
  if(!TAURI||!S)return;
  await avisarSuspensao();
  await temPlanoPago(); // reconfirma o plano uma vez por dia
  if(S?.papel!=='admin')return;
  let nif='';
  try{nif=(await inv('obter_empresa')).nif||''}catch(x){}
  if(!nif)return;
  let l=lerGuardado(nif);
  try{l=await consultarPlano(nif)}catch(x){}
  if(!l)return;
  const dias=Math.round((Date.parse(l.fim)-Date.parse(new Date().toLocaleDateString('sv')))/864e5);
  if(dias>30)return;
  e.textContent=`O seu plano termina ${dias===1?'amanhã':'dentro de '+dias+' dias'}. Renove no menu Planos.`;
  e.hidden=false;
}
// Verdadeiro se as funções pagas estão disponíveis. Sem servidor de licenças ou em experiência não há limites.
async function temPlanoPago(){
  if(!TAURI)return true;
  try{return await inv('plano_pago')}catch(x){return false}
}
async function verPlano(nif){
  const e=$('#planos-estado');
  e.hidden=!nif;
  if(e.hidden)return;
  const antes=lerGuardado(nif);
  e.textContent=antes?textoPlano(antes):'A verificar o plano…';
  try{
    const l=await consultarPlano(nif);
    e.textContent=l?textoPlano(l):'Está no plano grátis. Se já pagou, aguarde a confirmação e carregue em Recarregar.';
  }catch(x){if(!antes)e.textContent='Não foi possível verificar o plano.'}
}
addEventListener('hashchange',()=>abrirPlanos());
$('#planos-recarregar').addEventListener('click',()=>abrirPlanos(true));
$('#f-codigo').addEventListener('submit',async e=>{
  e.preventDefault();
  const f=e.target;
  try{await inv('activar_codigo',{codigo:f.elements.codigo.value});f.reset();aviso('Computador activado.')}catch(x){aviso(msg(x))}
});
$('#substituir').addEventListener('click',()=>{
  const f=$('#f-codigo'),codigo=f.elements.codigo.value;
  confirmar('Substituir computador','O computador há mais tempo sem ligação deixa de ter lugar. Só pode fazer 2 trocas por ano.','Substituir',async()=>{
    try{await inv('substituir_computador',{codigo});f.reset();aviso('Computador substituído e activado.')}catch(x){aviso(msg(x))}
  });
});
