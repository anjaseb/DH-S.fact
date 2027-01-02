'use strict';
// Ligação da interface à base de dados cifrada (comandos em Rust).
// Todo o texto vindo da base de dados é escapado antes de ser mostrado.
const $$=s=>document.querySelectorAll(s);
const esc=s=>String(s==null?'':s).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const TAURI=!!window.__TAURI__;
const inv=(c,a)=>TAURI?window.__TAURI__.core.invoke(c,a):(c.indexOf('listar')===0?Promise.resolve([]):Promise.reject('Indisponível no modo navegador.'));
const msg=e=>String((e&&e.message)||e);
const kzc=c=>(c/100).toLocaleString('pt-PT',c%100?{minimumFractionDigits:2,maximumFractionDigits:2}:{minimumFractionDigits:0,maximumFractionDigits:0})+' Kz';
// "350000", "350000,5" ou "350000.50" -> cêntimos inteiros (NaN se inválido)
function toCent(s){s=String(s).trim().replace(',','.');if(!/^\d+(\.\d{1,2})?$/.test(s))return NaN;const p=s.split('.');return (+p[0])*100+(+((p[1]||'')+'00').slice(0,2))}
function fromCent(c){const i=Math.floor(c/100),f=c%100;return f?i+','+String(f).padStart(2,'0'):String(i)}
const pct=bp=>(bp/100).toLocaleString('pt-PT',{maximumFractionDigits:2})+'%';

let S=null,CIFRA='',VERSAO='';
let EST=[],SER=[],CLI=[],ART=[];
let ESTSEL=null,BUSCA='',F_CLI=true,F_ART=true;

// ---------------------------------------------------------------- ecrãs de entrada
function gate(id){$('#gate').hidden=!id;$$('#gate>section').forEach(s=>s.hidden=s.id!==id);$('#app').hidden=!!id}
function mostrarErro(t){$('#g-erro-txt').textContent=t;gate('g-erro')}
function ligar(sel,fn){
  const f=$(sel),er=f.querySelector('.err');
  f.addEventListener('submit',async ev=>{
    ev.preventDefault();er.hidden=true;
    try{await fn(Object.fromEntries(new FormData(f)),f)}catch(x){er.textContent=msg(x);er.hidden=false}
  });
}
async function arrancar(){
  if(!TAURI){gate('g-browser');return}
  let e;
  try{e=await inv('estado_app')}catch(x){mostrarErro(msg(x));return}
  if(!e.bd_ok){mostrarErro(e.erro||'Erro desconhecido.');return}
  CIFRA=e.cifra||'';VERSAO=e.versao||'';
  if(!e.configurada){gate('g-setup');return}
  if(!e.sessao){gate('g-login');return}
  entrarApp(e.sessao);
}
$('#g-demo').addEventListener('click',()=>entrarApp({id:0,nome:'Demonstração',utilizador:'demo',papel:'admin'}));
ligar('#f-setup',async(d)=>{
  if(d.admin_senha!==d.admin_senha2)throw new Error('As senhas não coincidem.');
  delete d.admin_senha2;
  const s=await inv('configurar_inicial',{dados:d});
  $('#f-setup').reset();
  entrarApp(s);
  if(TAURI&&!await inv('modo_experiencia'))aviso('Antes de emitir: importe a chave de assinatura (Definições) e peça as séries à AGT.');
});
ligar('#f-login',async(d,f)=>{
  const s=await inv('entrar',{utilizador:d.utilizador,senha:d.senha});
  f.reset();entrarApp(s);
});
$('#sair').addEventListener('click',async()=>{try{await inv('sair')}catch(x){}S=null;location.hash='#painel';gate('g-login')});

async function entrarApp(s){
  S=s;gate(null);
  $('#w-nome').textContent=s.nome;
  $('#w-av').textContent=s.nome.split(/\s+/).filter(Boolean).slice(0,2).map(p=>p[0]).join('').toUpperCase()||'?';
  $$('[data-admin]').forEach(e=>e.hidden=s.papel!=='admin');
  document.body.classList.toggle('balcao',s.papel!=='admin');show();
  if(TAURI)modoReal();
  if(TAURI&&PRODUTOR.nome&&PRODUTOR.nif&&S.papel==='admin')inv('guardar_produtor',{nomeProdutor:PRODUTOR.nome,nifProdutor:PRODUTOR.nif}).catch(x=>console.error(x));
  carregarSistema();
  mostrarDispositivo();
  mostrarContingencia();
  await carregarBase();
  aoMostrar();
  if(TAURI)iniciarAgt();
  window.avisarPlano?.();
}
async function carregarBase(){
  try{
    const r=await Promise.all([inv('listar_estabelecimentos'),inv('listar_series'),TAURI?inv('obter_empresa'):Promise.resolve(null)]);
    EST=r[0];SER=r[1];
    $('#w-emp').textContent=r[2]?r[2].nome:'Modo navegador';
  }catch(x){EST=[];SER=[]}
  const act=EST.filter(e=>e.activo);
  if(!act.some(e=>String(e.id)===String(ESTSEL)))ESTSEL=act.length?act[0].id:null;
  $('#est').innerHTML=act.map(e=>`<option value="${e.id}"${String(e.id)===String(ESTSEL)?' selected':''}>${esc(e.nome)}</option>`).join('');
}
$('#est').addEventListener('change',e=>{ESTSEL=e.target.value;if(location.hash==='#nova')opcoesSerie()});

// ---------------------------------------------------------------- painel e envios à AGT (dados reais)
const MESES_CURTOS=['Jan','Fev','Mar','Abr','Mai','Jun','Jul','Ago','Set','Out','Nov','Dez'];
// Tira as marcas de demonstração. O estado da ligação à AGT é actualizado em agt.js.
function modoReal(){
  $('#p-demo').hidden=true;$('#agt-demo').hidden=true;
  const b=$('#sync');b.onclick=null;b.classList.add('off');b.lastChild.textContent='Sem ligação à AGT';b.title='A ligação à AGT está por configurar (Definições)';
}
function fmtCompacto(c){
  const v=c/100;
  if(v>=1e6)return (v/1e6).toFixed(1).replace('.',',')+'M';
  if(v>=1000)return Math.round(v/1000)+'k';
  return String(Math.round(v));
}
// D: documentos (como em listar_documentos); hoje: 'AAAA-MM-DD'. Não conta notas de crédito nem documentos anulados.
function calcPainel(D,hoje){
  const mes=hoje.slice(0,7);
  // As devoluções parciais descontam no valor do documento.
  const validos=D.filter(d=>d.tipo!=='NC'&&!d.anulado_por).map(d=>({...d,total_cent:d.total_cent-(d.creditado_cent||0)}));
  const doMes=validos.filter(d=>d.data_documento.slice(0,7)===mes);
  const soma=(a,f)=>a.reduce((t,d)=>t+f(d),0);
  const meses=[];let y=+hoje.slice(0,4),m=+hoje.slice(5,7);
  for(let i=0;i<6;i++){meses.unshift({chave:y+'-'+String(m).padStart(2,'0'),rotulo:MESES_CURTOS[m-1],total:0});m--;if(m===0){m=12;y--}}
  validos.forEach(d=>{const x=meses.find(k=>k.chave===d.data_documento.slice(0,7));if(x)x.total+=d.total_cent});
  return{
    facturado:soma(doMes,d=>d.total_cent),
    porReceber:soma(validos,d=>d.em_aberto_cent),
    recebido:soma(doMes,d=>d.tipo==='FR'?d.total_cent:d.pago_cent),
    emitidos:D.filter(d=>d.data_documento.slice(0,7)===mes).length,
    meses
  };
}
const liAtencao=(t,p,c)=>`<li><span><strong>${esc(t)}</strong> <span class="b ${c}">${c==='bd'?'Urgente':'Atenção'}</span></span><p>${esc(p)}</p></li>`;
async function carregarPainel(){
  if(!TAURI)return;
  let D=[];
  try{D=await inv('listar_documentos',{pesquisa:null,tipo:null})}catch(x){console.error(x);return}
  const r=calcPainel(D,hojeAO());
  const E=await mapaEstadosAgt();
  $('#k-fact').textContent=kzc(r.facturado);$('#k-rec').textContent=kzc(r.porReceber);
  $('#k-pago').textContent=kzc(r.recebido);$('#k-n').textContent=r.emitidos;
  $('#t-rec').innerHTML=D.length?D.slice(0,5).map(d=>`<tr><td>${esc(d.documento_no)}</td><td>${esc(d.cliente_nome)}</td><td class="r">${kzc(d.total_cent)}</td><td>${badgeEnvio(E[d.documento_no])}</td></tr>`).join(''):'<tr><td colspan="4" class="sub">Ainda não há documentos emitidos.</td></tr>';
  const max=Math.max(1,...r.meses.map(m=>m.total));
  $('#bars').innerHTML=r.meses.map(m=>`<div>${fmtCompacto(m.total)}<span></span>${m.rotulo}</div>`).join('');
  // a política de segurança não deixa estilos em atributos: a altura põe-se por código
  document.querySelectorAll('#bars span').forEach((e,i)=>{e.style.height=Math.max(2,Math.round(r.meses[i].total/max*82))+'%'});
  let cert=null,chave={existe:true},cop={ultima:'x',dias:0},af=[];
  try{cert=await inv('obter_certificado')}catch(x){}
  try{chave=await inv('estado_chave')}catch(x){}
  try{cop=await inv('estado_copia')}catch(x){}
  try{af=await inv('listar_a_facturar')}catch(x){}
  const av=[];
  if(!chave.existe)av.push(liAtencao('Falta a chave de assinatura','Sem ela não se emite nenhum documento. Importe-a em Definições.','bd'));
  if(!cert)av.push(liAtencao('Programa sem número de certificação','Todos os documentos saem com a faixa "Documento sem valor fiscal". O número vem incluído na versão certificada do programa.','wn'));
  if(!cop.ultima)av.push(liAtencao('Ainda não há cópia de segurança','Faça uma em Definições e guarde-a fora deste computador.','wn'));
  else if(cop.dias>=7)av.push(liAtencao('Cópia de segurança com '+cop.dias+' dias','Convém fazer uma nova em Definições.','wn'));
  if(af.length)av.push(liAtencao(af.length+(af.length===1?' factura de contrato por emitir':' facturas de contratos por emitir'),'Veja em Contratos > Facturas a emitir.','wn'));
  try{const n=(await inv('listar_artigos',{pesquisa:null,soActivos:true})).filter(stockBaixo).length;
    if(n)av.push(liAtencao(n+(n===1?' produto com stock baixo':' produtos com stock baixo'),'Veja em Artigos.','wn'));}catch(x){console.error(x)}
  try{if(!await inv('modo_experiencia')){
    const [ests,sers]=await Promise.all([inv('listar_estabelecimentos'),inv('listar_series')]);
    seriesEmFalta(ests,sers,hojeAO()).forEach(f=>av.push(liAtencao('Faltam séries de '+f.ano,f.estabelecimento+': '+f.tipos.join(', ')+'. Peça-as à AGT em Definições > Séries.','wn')));
  }}catch(x){console.error(x)}
  (await avisosEnvio()).forEach(x=>av.push(x));
  $('#q-dash').innerHTML=av.length?av.join(''):'<li><p>Nada a assinalar.</p></li>';
  await passosIniciais();
  await badgeAGT();
}
function poeBadge(n){const i=$('#agt-n');if(!i)return;i.textContent=n>99?'99+':n;i.hidden=!n}
async function badgeAGT(){
  if(!TAURI)return;
  try{const e=await inv('estado_agt');poeBadge(e.pendentes+e.rejeitados)}catch(x){}
}

// ---------------------------------------------------------------- navegação
function aoMostrar(){
  if(!S)return;
  const h=(location.hash||'#painel').slice(1);
  if(h==='painel')carregarPainel();
  else if(h==='agt')carregarEnviosAgt();
  else badgeAGT();
  if(h==='clientes')carregarClientes();
  else if(h==='artigos')carregarArtigos();
  else if(h==='definicoes')carregarDefinicoes();
  else if(h==='nova')prepararNova();
  else if(h==='documentos')carregarDocumentos();
  else if(h==='pagamentos')carregarRecibos();
  else if(h==='contratos')carregarContratos();
  else if(h==='relatorios')carregarRelatorios();
}
addEventListener('hashchange',aoMostrar);

// ---------------------------------------------------------------- diálogos
function abrir(id,titulo,valores){
  const d=$(id),f=d.querySelector('form');
  f.reset();f.querySelector('.err').hidden=true;
  if(titulo)d.querySelector('h2').textContent=titulo;
  if(valores)Object.keys(valores).forEach(k=>{if(f.elements[k])f.elements[k].value=valores[k]==null?'':valores[k]});
  d.showModal();
  const p=f.querySelector('input:not([type=hidden])');if(p)p.focus();
  return f;
}
$$('[data-fechar]').forEach(b=>b.addEventListener('click',()=>b.closest('dialog').close()));

// ---------------------------------------------------------------- clientes
let t_busca;
$('#busca').addEventListener('input',e=>{
  BUSCA=e.target.value.trim();clearTimeout(t_busca);
  t_busca=setTimeout(()=>{if(location.hash==='#artigos')carregarArtigos();else if(location.hash==='#clientes')carregarClientes();else if(location.hash==='#documentos')carregarDocumentos();else if(location.hash==='#pagamentos')carregarRecibos()},200);
});
$('#busca').addEventListener('keydown',e=>{if(e.key==='Enter'&&!['#clientes','#artigos','#documentos','#pagamentos'].includes(location.hash))location.hash='#clientes'});
$('#cli-filtro').addEventListener('click',e=>{const c=e.target.closest('.chip');if(c){F_CLI=c.dataset.f==='1';carregarClientes()}});
async function carregarClientes(){
  try{CLI=await inv('listar_clientes',{pesquisa:BUSCA||null,soActivos:F_CLI})}catch(x){CLI=[];console.error(x)}
  $('#t-cli').innerHTML=CLI.map(c=>`<tr><td>${esc(c.nome)}</td><td>${esc(c.nif)}</td><td>${esc([c.telefone,c.email].filter(Boolean).join(' · ')||'—')}</td><td>${esc(c.cidade||'—')}</td><td><span class="b ${c.activo?'ok':'wn'}">${c.activo?'Activo':'Inactivo'}</span></td><td class="r"><button class="lnk2" data-a="edit" data-id="${c.id}">Editar</button> <button class="lnk2" data-a="estado" data-id="${c.id}">${c.activo?'Desactivar':'Activar'}</button></td></tr>`).join('');
  $('#cli-vazio').hidden=CLI.length>0;
}
$('#cli-novo').addEventListener('click',()=>abrir('#d-cli','Novo cliente',{pais:'AO'}));
$('#t-cli').addEventListener('click',async e=>{
  const b=e.target.closest('button');if(!b)return;
  const c=CLI.find(x=>String(x.id)===b.dataset.id);if(!c)return;
  if(b.dataset.a==='edit')abrir('#d-cli','Editar cliente',{id:c.id,nome:c.nome,nif:c.nif,pais:c.pais,morada:c.morada,cidade:c.cidade,telefone:c.telefone,email:c.email});
  else{try{await inv('alterar_estado_cliente',{id:c.id,activo:!c.activo});carregarClientes()}catch(x){alert(msg(x))}}
});
ligar('#f-cli',async(d,f)=>{
  const id=d.id?+d.id:null;delete d.id;
  await inv('guardar_cliente',{dados:Object.assign({id:id},d)});
  f.closest('dialog').close();carregarClientes();
});

// ---------------------------------------------------------------- artigos
$('#art-filtro').addEventListener('click',e=>{const c=e.target.closest('.chip');if(c){F_ART=c.dataset.f==='1';carregarArtigos()}});
const stockBaixo=a=>a.activo&&a.tipo==='produto'&&a.stock_minimo_milesimos>0&&a.stock_milesimos<=a.stock_minimo_milesimos;
async function carregarArtigos(){
  try{ART=await inv('listar_artigos',{pesquisa:BUSCA||null,soActivos:F_ART})}catch(x){ART=[];console.error(x)}
  $('#t-art').innerHTML=ART.map(a=>`<tr><td>${esc(a.codigo)}</td><td>${esc(a.descricao)}</td><td>${a.tipo==='servico'?'Serviço':'Produto'}</td><td class="r">${kzc(a.preco_centimos)}${a.unidade&&a.unidade!=='un'?' / '+esc(a.unidade):''}</td>${S&&S.papel==='admin'?`<td class="r">${a.custo_centimos?kzc(a.custo_centimos):'—'}</td>`:''}<td class="r">${a.tipo!=='produto'?'—':fmtQtd(a.stock_milesimos)+(stockBaixo(a)?' <span class="b wn">Baixo</span>':'')}</td><td>${a.taxa_iva_bp===0?'Isento'+(a.codigo_isencao?' ('+esc(a.codigo_isencao)+')':''):pct(a.taxa_iva_bp)+' '+esc(a.codigo_iva)}</td><td><span class="b ${a.activo?'ok':'wn'}">${a.activo?'Activo':'Inactivo'}</span></td><td class="r"><button class="lnk2" data-a="edit" data-id="${a.id}">Editar</button> <button class="lnk2" data-a="estado" data-id="${a.id}">${a.activo?'Desactivar':'Activar'}</button></td></tr>`).join('');
  $('#art-vazio').hidden=ART.length>0;
  const repor=ART.filter(stockBaixo).map(a=>a.descricao+' ('+fmtQtd(a.stock_milesimos)+')');
  const valor=ART.reduce((s,a)=>s+(a.tipo==='produto'&&a.stock_milesimos>0?Math.round(a.stock_milesimos*a.custo_centimos/1000):0),0);
  $('#art-resumo').textContent=(S&&S.papel==='admin'?'Valor do stock a preço de custo: '+kzc(valor)+'. ':'')+(repor.length?'A repor: '+repor.join(', ')+'.':'');
}
// Isento (IVA 0%) pede código e motivo de isenção; o tipo de taxa acompanha.
function sincArtigo(){
  const f=$('#f-art'),taxa=toCent(f.elements.taxa.value),zero=taxa===0;
  $('#l-isen').hidden=!zero;
  $('#l-stock').hidden=f.elements.tipo.value!=='produto';
  if(zero)f.elements.codigo_iva.value='ISE';else if(f.elements.codigo_iva.value==='ISE'&&!isNaN(taxa))f.elements.codigo_iva.value='NOR';
}
$('#f-art').elements.taxa.addEventListener('input',sincArtigo);
$('#f-art').elements.tipo.addEventListener('change',e=>{$('#f-art').elements.tipo_operacao.value=e.target.value==='produto'?'TB':'SG';sincArtigo()});
$('#art-novo').addEventListener('click',()=>{abrir('#d-art','Novo artigo',{tipo:'servico',taxa:'14',unidade:'un',codigo_iva:'NOR',tipo_operacao:'SG'});sincArtigo()});
$('#t-art').addEventListener('click',async e=>{
  const b=e.target.closest('button');if(!b)return;
  const a=ART.find(x=>String(x.id)===b.dataset.id);if(!a)return;
  if(b.dataset.a==='edit'){abrir('#d-art','Editar artigo',{id:a.id,codigo:a.codigo,tipo:a.tipo,descricao:a.descricao,preco:fromCent(a.preco_centimos),custo:a.custo_centimos?fromCent(a.custo_centimos):'',stock:fromMilli(a.stock_milesimos),minimo:fromMilli(a.stock_minimo_milesimos),taxa:fromCent(a.taxa_iva_bp),unidade:a.unidade,motivo:a.motivo_isencao,codigo_iva:a.codigo_iva,codigo_isencao:a.codigo_isencao,tipo_operacao:a.tipo_operacao});sincArtigo()}
  else{try{await inv('alterar_estado_artigo',{id:a.id,activo:!a.activo});carregarArtigos()}catch(x){alert(msg(x))}}
});
ligar('#f-art',async(d,f)=>{
  const preco=toCent(d.preco),taxa=toCent(d.taxa),custo=(d.custo||'').trim()?toCent(d.custo):0;
  const qtd=v=>d.tipo==='produto'&&(v||'').trim()?toMilli(v):0,neg=(d.stock||'').trim().startsWith('-'),stock=neg?-qtd(d.stock.trim().slice(1)):qtd(d.stock),minimo=qtd(d.minimo);
  if(isNaN(stock)||isNaN(minimo))throw new Error('Stock inválido. Use algarismos e, se quiser, vírgula com até 3 casas.');
  if(isNaN(preco))throw new Error('Preço inválido. Use algarismos e, se quiser, vírgula com até 2 casas.');
  if(isNaN(custo))throw new Error('Custo inválido. Use algarismos e, se quiser, vírgula com até 2 casas.');
  if(isNaN(taxa))throw new Error('IVA inválido. Use algarismos e, se quiser, vírgula com até 2 casas.');
  await inv('guardar_artigo',{dados:{id:d.id?+d.id:null,codigo:d.codigo,descricao:d.descricao,tipo:d.tipo,unidade:d.unidade,preco_centimos:preco,custo_centimos:custo,stock_milesimos:stock,stock_minimo_milesimos:minimo,taxa_iva_bp:taxa,motivo_isencao:d.motivo,codigo_iva:d.codigo_iva,codigo_isencao:d.codigo_isencao,tipo_operacao:d.tipo_operacao}});
  f.closest('dialog').close();carregarArtigos();
});

// ---------------------------------------------------------------- definições
async function carregarDefinicoes(){
  $('#ver').value=TAURI?'DH s.fact '+VERSAO:'Modo navegador (demonstração)';
  $('#ac-versao').value=TAURI?VERSAO:'Modo navegador (demonstração)';
  $('#cifra').value=CIFRA?'Cifrada (SQLCipher '+CIFRA+')':'Indisponível no modo navegador';
  await carregarBase();
  $('#t-est').innerHTML=EST.map(e=>`<tr><td>${esc(e.nome)}</td><td>${esc(e.morada)}</td><td><span class="b ${e.activo?'ok':'wn'}">${e.activo?'Activo':'Inactivo'}</span></td></tr>`).join('');
  $('#t-ser').innerHTML=SER.map(s=>`<tr><td>${esc(s.estabelecimento)}</td><td>${esc(s.tipo_documento)}</td><td>${esc(s.codigo)}${s.contingencia?' (contingência)':''}</td><td>${s.ano}</td></tr>`).join('');
  $('#ser-vazio').hidden=SER.length>0;
  const adm=S&&S.papel==='admin';
  $('#est-novo').hidden=!adm;$('#ser-avancado').hidden=!adm;$('#emp-guardar').hidden=!adm;
  const f=$('#f-emp');
  try{
    const e=await inv('obter_empresa');
    ['nome','nif','morada','telefone','email'].forEach(k=>{f.elements[k].value=e[k]==null?'':e[k]});
  }catch(x){}
  Array.from(f.elements).forEach(el=>{if(el.tagName==='INPUT')el.disabled=!adm});
  $('#ch-importar').hidden=!adm;$('#ch-testar').hidden=!adm;
  carregarChave();
  carregarCertificado();
  carregarDefinicoesAgt();
  carregarLogo();
  carregarCopia();
}
ligar('#f-emp',async(d,f)=>{
  const m=f.querySelector('.ok-msg');m.hidden=true;
  await inv('guardar_empresa',{dados:{nome:d.nome,nif:d.nif,morada:d.morada,telefone:d.telefone,email:d.email}});
  m.textContent='Guardado.';m.hidden=false;
  const e=await inv('obter_empresa');$('#w-emp').textContent=e.nome;
});
$('#est-novo').addEventListener('click',()=>abrir('#d-est'));
ligar('#f-est',async(d,f)=>{await inv('criar_estabelecimento',{dados:d});f.closest('dialog').close();await carregarBase();carregarDefinicoes()});
$('#ser-nova').addEventListener('click',()=>{
  const f=abrir('#d-ser');
  $('#s-est').innerHTML=EST.filter(e=>e.activo).map(e=>`<option value="${e.id}">${esc(e.nome)}</option>`).join('');
  f.elements.ano.value=String(new Date().getFullYear());
});
ligar('#f-ser',async(d,f)=>{
  const ano=parseInt(d.ano,10);
  if(!/^\d{4}$/.test(d.ano)||isNaN(ano))throw new Error('Ano inválido.');
  await inv('registar_serie',{dados:{estabelecimento_id:+d.estabelecimento_id,tipo_documento:d.tipo_documento,codigo:d.codigo,ano:ano,contingencia:!!$('#f-ser').elements.contingencia.checked}});
  f.closest('dialog').close();await carregarBase();carregarDefinicoes();
});

// ---------------------------------------------------------------- pagamentos e recibos
async function carregarRecibos(){
  let R=[];
  try{R=await inv('listar_recibos',{pesquisa:BUSCA||null})}catch(x){console.error(x)}
  $('#t-pag').innerHTML=R.map(r=>`<tr><td>${esc(r.documento_no)}</td><td>${esc(r.data_documento)}</td><td>${esc(r.cliente_nome)}<br><span class="sub">${esc(r.cliente_nif)}</span></td><td>${esc(r.forma_pagamento)}${r.referencia_pagamento?'<br><span class="sub">'+esc(r.referencia_pagamento)+'</span>':''}</td><td>${esc(r.documentos)}</td><td class="r">${kzc(r.total_cent)}</td><td class="r"><button class="lnk2" data-id="${r.id}">Ver</button></td></tr>`).join('');
  $('#pag-vazio').hidden=R.length>0;
}
$('#t-pag').addEventListener('click',async e=>{
  const b=e.target.closest('button');if(!b)return;
  let d;try{d=await inv('obter_recibo',{id:+b.dataset.id})}catch(x){alert(msg(x));return}
  const r=d.resumo;REC_ID=r.id;
  $('#dr-titulo').textContent='Recibo '+r.documento_no;
  $('#dr-sub').textContent=`${r.cliente_nome} · NIF ${r.cliente_nif} · ${r.data_documento} · ${r.forma_pagamento}${r.referencia_pagamento?' · '+r.referencia_pagamento:''} · registado em ${d.data_registo}`;
  $('#dr-itens').innerHTML=d.itens.map(i=>`<tr><td>${esc(i.documento_no)}</td><td class="r">${kzc(i.valor_cent)}</td></tr>`).join('');
  $('#dr-total').textContent=kzc(r.total_cent);
  $('#d-rec').showModal();
});
let EMABERTO=[];
$('#pag-novo').addEventListener('click',async()=>{
  try{CLI=await inv('listar_clientes',{pesquisa:null,soActivos:true})}catch(x){CLI=[]}
  const f=abrir('#d-pag');
  $('#p-cli').innerHTML='<option value="">Consumidor final (999999999)</option>'+CLI.map(c=>`<option value="${c.id}">${esc(c.nome)} · ${esc(c.nif)}</option>`).join('');
  const ss=SER.filter(s=>s.activa&&s.tipo_documento==='RG'&&String(s.estabelecimento_id)===String(ESTSEL));
  $('#p-serie').innerHTML=ss.length?ss.map(s=>`<option value="${s.id}">${esc(s.tipo_documento)} ${esc(s.codigo)} · ${s.ano}</option>`).join(''):'<option value="">Sem série RG (registe em Definições)</option>';
  $('#p-data').value=new Date(Date.now()+3600000).toISOString().slice(0,10);
  await carregarEmAberto();
});
async function carregarEmAberto(){
  const v=$('#p-cli').value;
  try{EMABERTO=await inv('listar_em_aberto',{clienteId:v?+v:null})}catch(x){EMABERTO=[]}
  $('#p-docs').innerHTML=EMABERTO.map(d=>`<tr><td><input type="checkbox" class="p-ck" data-id="${d.id}"></td><td>${esc(d.documento_no)}</td><td>${esc(d.data_documento)}</td><td class="r">${kzc(d.em_aberto_cent)}</td><td><input class="p-val" inputmode="decimal" data-id="${d.id}" disabled></td></tr>`).join('');
  $('#p-vazio').hidden=EMABERTO.length>0;
  totalRecibo();
}
$('#p-cli').addEventListener('change',carregarEmAberto);
$('#p-docs').addEventListener('change',e=>{
  if(e.target.classList.contains('p-ck')){
    const d=EMABERTO.find(x=>String(x.id)===e.target.dataset.id),i=$('#p-docs').querySelector('.p-val[data-id="'+e.target.dataset.id+'"]');
    i.disabled=!e.target.checked;i.value=e.target.checked?fromCent(d.em_aberto_cent):'';
    totalRecibo();
  }
});
$('#p-docs').addEventListener('input',totalRecibo);
function itensRecibo(){
  const itens=[];let erro=null;
  $$('#p-docs .p-ck').forEach(ck=>{
    if(!ck.checked)return;
    const v=toCent($('#p-docs').querySelector('.p-val[data-id="'+ck.dataset.id+'"]').value);
    if(isNaN(v)||v<=0)erro='Indique um valor válido em todas as facturas escolhidas.';else itens.push({documento_id:+ck.dataset.id,valor_cent:v});
  });
  return {itens,erro};
}
function totalRecibo(){const r=itensRecibo();const t=r.itens.reduce((a,i)=>a+i.valor_cent,0);$('#p-total').textContent=kzc(t);trocoDe('tr-pag',Math.max(0,t-(toCent($('#p-ret').value)||0)-(toCent($('#p-cat').value)||0)))}
$('#p-ret').addEventListener('input',totalRecibo);$('#p-cat').addEventListener('input',totalRecibo);
ligar('#f-pag',async(d,f)=>{
  const r=itensRecibo();
  if(r.erro)throw new Error(r.erro);
  if(!r.itens.length)throw new Error('Escolha pelo menos uma factura a regularizar.');
  if(!d.serie_id)throw new Error('Registe primeiro uma série do tipo RG em Definições.');
  const retido=d.retido.trim()?toCent(d.retido):0,cativo=d.cativo.trim()?toCent(d.cativo):0;
  if(!(retido>=0)||!(cativo>=0))throw new Error('Indique valores válidos para a retenção e o IVA cativo.');
  const rec=await inv('emitir_recibo',{dados:{serie_id:+d.serie_id,data_documento:d.data,cliente_id:d.cliente_id?+d.cliente_id:null,forma_pagamento:d.forma,referencia_pagamento:d.referencia,itens:r.itens,retido_cent:retido,cativo_cent:cativo}});
  if(typeof enviarAposEmitir==='function')enviarAposEmitir();
  f.closest('dialog').close();carregarRecibos();aviso('Recibo '+rec.documento_no+' emitido.');
  abrirFolha('folha_recibo',rec.id);
});

// ---------------------------------------------------------------- contratos
let CONF=null;
function confirmar(titulo,texto,botao,fn){CONF=fn;abrir('#d-conf',titulo);$('#cf-p').textContent=texto;$('#cf-ok').textContent=botao}
ligar('#f-conf',async(d,f)=>{await CONF();f.closest('dialog').close()});

let F_CON=true,CONT=[],AFACT=[],CONT_EDIT=null;
const NOME_MESES={1:'Mensal',2:'Bimestral',3:'Trimestral',6:'Semestral',12:'Anual'};
$('#con-filtro').addEventListener('click',e=>{const c=e.target.closest('.chip');if(c){F_CON=c.dataset.f==='1';carregarContratos()}});
const hojeAO=()=>new Date(Date.now()+3600000).toISOString().slice(0,10);
const dataPT=s=>s?s.split('-').reverse().join('/'):'—';
function serieOpcoes(estId){
  const ss=SER.filter(s=>s.activa&&s.tipo_documento==='FT'&&s.estabelecimento_id===estId);
  return ss.length?ss.map(s=>`<option value="${s.id}">${esc(s.tipo_documento)} ${esc(s.codigo)} · ${s.ano}</option>`).join(''):'<option value="">Sem série FT</option>';
}
async function carregarContratos(){
  try{[CONT,AFACT,SER]=await Promise.all([inv('listar_contratos',{soActivos:F_CON}),inv('listar_a_facturar'),inv('listar_series')])}catch(x){CONT=[];AFACT=[];console.error(x)}
  $('#t-con').innerHTML=CONT.map(c=>`<tr><td>${esc(c.cliente_nome)}</td><td>${esc(c.descricao)}${c.bloqueio?'<br><span class="sub">'+esc(c.bloqueio)+'</span>':''}</td><td>${NOME_MESES[c.meses]||c.meses+' meses'}</td><td class="r">${kzc(c.total_periodo_cent)}</td><td>${c.estado==='activo'?dataPT(c.proxima):'—'}</td><td><span class="b ${c.estado==='activo'?'ok':'wn'}">${c.estado==='activo'?'Activo':c.estado==='suspenso'?'Suspenso':'Terminado'}</span></td><td class="r"><button class="lnk2" data-a="ver" data-id="${c.id}">Ver</button>${c.estado!=='terminado'?` <button class="lnk2" data-a="edit" data-id="${c.id}">Editar</button> <button class="lnk2" data-a="${c.estado==='activo'?'susp':'ret'}" data-id="${c.id}">${c.estado==='activo'?'Suspender':'Retomar'}</button> <button class="lnk2" data-a="term" data-id="${c.id}">Terminar</button>`:''}</td></tr>`).join('');
  $('#con-vazio').hidden=CONT.length>0;
  $('#con-afact').hidden=!AFACT.length;$('#con-n').textContent=AFACT.length;
  $('#t-afact').innerHTML=AFACT.map((a,i)=>`<tr><td><input type="checkbox" class="af-ck" data-i="${i}"${a.bloqueio?' disabled':' checked'}></td><td>${esc(a.cliente_nome)}<br><span class="sub">${esc(a.descricao)}${a.bloqueio?' · '+esc(a.bloqueio):''}</span></td><td>${esc(a.rotulo)}</td><td><select class="af-serie" data-i="${i}">${serieOpcoes(a.estabelecimento_id)}</select></td><td class="r">${kzc(a.total_cent)}</td></tr>`).join('');
  totalAFacturar();
}
function seleccionadas(){return $$('#t-afact .af-ck').length?Array.from($$('#t-afact .af-ck')).filter(c=>c.checked).map(c=>AFACT[+c.dataset.i]):[]}
function totalAFacturar(){const s=seleccionadas();$('#afact-sel').textContent=s.length+' seleccionada(s) · '+kzc(s.reduce((q,a)=>q+a.total_cent,0));$('#afact-emitir').disabled=!s.length}
$('#t-afact').addEventListener('change',totalAFacturar);
$('#afact-emitir').addEventListener('click',()=>{
  const sel=Array.from($$('#t-afact .af-ck')).filter(c=>c.checked).map(c=>({a:AFACT[+c.dataset.i],serie:$('#t-afact').querySelector('.af-serie[data-i="'+c.dataset.i+'"]').value}));
  if(!sel.length)return;
  if(sel.some(s=>!s.serie)){alert('Falta uma série do tipo FT para o estabelecimento de um dos contratos. Registe-a em Definições.');return}
  const total=sel.reduce((q,s)=>q+s.a.total_cent,0);
  confirmar('Emitir facturas',`Vai emitir ${sel.length} factura(s), no total de ${kzc(total)} (valor estimado com os preços actuais). Cada factura é numerada, assinada e não pode ser alterada nem apagada.`,'Emitir',async()=>{
    let n=0;
    try{for(const s of sel){await inv('emitir_periodo',{contratoId:s.a.contrato_id,periodoInicio:s.a.periodo_inicio,serieId:+s.serie});n++}}
    catch(x){await carregarContratos();throw new Error('Foram emitidas '+n+' de '+sel.length+'. Parou em: '+msg(x))}
    await carregarContratos();aviso(n+' factura(s) emitida(s). Veja-as em Documentos.');
  });
});
$('#t-con').addEventListener('click',async e=>{
  const b=e.target.closest('button');if(!b)return;
  const c=CONT.find(x=>String(x.id)===b.dataset.id);if(!c)return;
  if(b.dataset.a==='ver')verContrato(c.id);
  else if(b.dataset.a==='edit')editarContrato(c.id);
  else if(b.dataset.a==='susp')confirmar('Suspender contrato',`Enquanto estiver suspenso, "${c.descricao}" não gera facturas.`,'Suspender',async()=>{await inv('alterar_estado_contrato',{id:c.id,novoEstado:'suspenso',retomarDe:null});carregarContratos()});
  else if(b.dataset.a==='term')confirmar('Terminar contrato',`"${c.descricao}" deixa de facturar e não pode ser reaberto. As facturas já emitidas não se alteram.`,'Terminar',async()=>{await inv('alterar_estado_contrato',{id:c.id,novoEstado:'terminado',retomarDe:null});carregarContratos()});
  else if(b.dataset.a==='ret'){CONT_EDIT=c;abrir('#d-retomar');$('#rt-data').value=hojeAO()}
});
ligar('#f-retomar',async(d,f)=>{await inv('alterar_estado_contrato',{id:CONT_EDIT.id,novoEstado:'activo',retomarDe:d.data});f.closest('dialog').close();carregarContratos()});
async function verContrato(id){
  let d;try{d=await inv('obter_contrato',{id})}catch(x){alert(msg(x));return}
  const r=d.resumo;
  $('#cd-titulo').textContent=r.descricao;
  $('#cd-sub').textContent=`${r.cliente_nome} · ${NOME_MESES[r.meses]||r.meses+' meses'} · desde ${dataPT(r.data_inicio)}${r.data_fim?' até '+dataPT(r.data_fim):''} · facturar a partir de ${dataPT(r.facturar_desde)} · por período ${kzc(r.total_periodo_cent)}`;
  $('#cd-linhas').innerHTML=d.linhas.map(l=>`<tr><td>${esc(l.codigo)} · ${esc(l.descricao)}${l.activo?'':' <span class="b bd">inactivo</span>'}</td><td class="r">${fmtQtd(l.quantidade_milesimos)}</td><td class="r">${kzc(l.preco_cent)}</td><td>${l.taxa_iva_bp===0?'Isento':pct(l.taxa_iva_bp)}</td></tr>`).join('');
  const o=$('#cd-obs');o.textContent=d.observacoes||'';o.hidden=!d.observacoes;
  $('#cd-facturas').innerHTML=d.facturas.map(f=>`<tr><td>${dataPT(f.periodo_inicio)}</td><td>${esc(f.documento_no)}</td><td class="r">${kzc(f.total_cent)}</td><td>${f.anulada_por?'<span class="b bd">Anulada ('+esc(f.anulada_por)+')</span>':'<span class="b ok">Emitida</span>'}</td></tr>`).join('');
  $('#cd-vazio').hidden=d.facturas.length>0;
  $('#d-con-det').showModal();
}
// editor de contrato
function linhaContrato(artigoId,qtd){
  const tr=document.createElement('tr');
  tr.innerHTML=`<td><select class="cl-art"><option value="">Escolher artigo…</option>${ART.map(a=>`<option value="${a.id}"${String(a.id)===String(artigoId)?' selected':''}>${esc(a.codigo)} · ${esc(a.descricao)}${a.activo?'':' (inactivo)'}</option>`).join('')}</select></td><td><input class="cl-qtd" inputmode="decimal" value="${esc(qtd||'1')}"></td><td><button type="button" class="lnk2 cl-x" title="Remover">×</button></td>`;
  $('#c-linhas').append(tr);
}
$('#c-add').addEventListener('click',()=>linhaContrato());
$('#c-linhas').addEventListener('click',e=>{if(e.target.classList.contains('cl-x')&&$$('#c-linhas tr').length>1)e.target.closest('tr').remove()});
async function abrirContrato(titulo,valores,linhas,bloqueado){
  try{[CLI,ART]=await Promise.all([inv('listar_clientes',{pesquisa:null,soActivos:true}),inv('listar_artigos',{pesquisa:null,soActivos:false})])}catch(x){CLI=[];ART=[]}
  const f=abrir('#d-con',titulo,valores);
  $('#c-cli').innerHTML=CLI.map(c=>`<option value="${c.id}">${esc(c.nome)} · ${esc(c.nif)}</option>`).join('');
  $('#c-est').innerHTML=EST.filter(e=>e.activo).map(e=>`<option value="${e.id}">${esc(e.nome)}</option>`).join('');
  if(valores){['cliente_id','estabelecimento_id'].forEach(k=>{if(valores[k]!=null)f.elements[k].value=String(valores[k])})}
  $('#c-linhas').innerHTML='';
  (linhas&&linhas.length?linhas:[{artigo_id:'',qtd:'1'}]).forEach(l=>linhaContrato(l.artigo_id,l.qtd));
  ['cliente_id','estabelecimento_id','meses','data_inicio'].forEach(k=>{f.elements[k].disabled=!!bloqueado});
  $('#c-aviso').textContent=(bloqueado?'Este contrato já tem facturas: o cliente, o estabelecimento, a periodicidade e a data de início já não se alteram. ':'')+'O preço de cada factura vem do artigo. Para um preço acordado com este cliente, crie um artigo próprio. As alterações valem só para as facturas seguintes.';
}
$('#con-novo').addEventListener('click',()=>abrirContrato('Novo contrato',{meses:'1',data_inicio:hojeAO()},null,false));
async function editarContrato(id){
  let d;try{d=await inv('obter_contrato',{id})}catch(x){alert(msg(x));return}
  const r=d.resumo;CONT_EDIT=r;
  await abrirContrato('Editar contrato',{id:r.id,descricao:r.descricao,meses:String(r.meses),data_inicio:r.data_inicio,data_fim:r.data_fim,facturar_desde:r.facturar_desde,observacoes:d.observacoes,cliente_id:r.cliente_id,estabelecimento_id:r.estabelecimento_id},d.linhas.map(l=>({artigo_id:l.artigo_id,qtd:fromMilli(l.quantidade_milesimos)})),r.n_facturas>0);
  CONT_EDIT.bloqueado=r.n_facturas>0;
}
ligar('#f-con',async(d,f)=>{
  const linhas=[];
  for(const tr of $$('#c-linhas tr')){
    const a=tr.querySelector('.cl-art').value,q=toMilli(tr.querySelector('.cl-qtd').value);
    if(!a)continue;
    if(isNaN(q)||q<=0)throw new Error('Quantidade inválida (use até 3 casas decimais).');
    linhas.push({artigo_id:+a,quantidade_milesimos:q});
  }
  const bl=!!(CONT_EDIT&&d.id&&CONT_EDIT.bloqueado),e=bl?CONT_EDIT:null;
  const v=k=>f.elements[k].value;
  await inv('guardar_contrato',{dados:{id:d.id?+d.id:null,cliente_id:+(e?e.cliente_id:v('cliente_id')),estabelecimento_id:+(e?e.estabelecimento_id:v('estabelecimento_id')),descricao:d.descricao,meses:+(e?e.meses:v('meses')),data_inicio:e?e.data_inicio:v('data_inicio'),facturar_desde:d.facturar_desde||null,data_fim:d.data_fim||null,observacoes:d.observacoes,linhas}});
  f.closest('dialog').close();CONT_EDIT=null;carregarContratos();
});

// ---------------------------------------------------------------- impressão e PDF
// QR da AGT: PNG de 350x350 px com o logótipo ao centro (img/logo-agt.png).
const LOGO_AGT=new Image();LOGO_AGT.src='img/logo-agt.png';
function svgQr(q){
  const n=q.largura,m=q.modulos,quiet=4,lado=350,px=Math.floor(lado/(n+quiet*2)),ini=Math.floor((lado-n*px)/2);
  const c=document.createElement('canvas');c.width=c.height=lado;
  const g=c.getContext('2d');
  g.fillStyle='#fff';g.fillRect(0,0,lado,lado);
  g.fillStyle='#000';
  for(let y=0;y<n;y++)for(let x=0;x<n;x++)if(m[y*n+x]==='1')g.fillRect(ini+x*px,ini+y*px,px,px);
  if(LOGO_AGT.complete&&LOGO_AGT.naturalWidth){
    // cerca de 5% da imagem (a AGT exige menos de 20%), para o código continuar legível
    const max=Math.round(n*px*0.22),f=max/Math.max(LOGO_AGT.naturalWidth,LOGO_AGT.naturalHeight);
    const w=Math.round(LOGO_AGT.naturalWidth*f),h=Math.round(LOGO_AGT.naturalHeight*f),x=Math.round((lado-w)/2),y=Math.round((lado-h)/2);
    g.fillStyle='#fff';g.fillRect(x-4,y-4,w+8,h+8);
    g.drawImage(LOGO_AGT,x,y,w,h);
  }
  return `<img class="qr" src="${c.toDataURL('image/png')}" width="${lado}" height="${lado}" alt="Código QR de validação da AGT">`;
}
function blocoEntidade(e,rotulo){
  return `<div><h3>${rotulo}</h3><b>${esc(e.nome)}</b><br>NIF ${esc(e.nif)}${e.morada?'<br>'+esc(e.morada):''}${e.pais&&e.pais!=='AO'?'<br>País: '+esc(e.pais):''}${e.telefone?'<br>Tel. '+esc(e.telefone):''}${e.email?'<br>'+esc(e.email):''}</div>`;
}
function htmlOperacao(f){
  if(!f.operacao_em)return '';
  const rotulo=f.tipo==='FA'?'Pagamento antecipado':'Entrega dos bens / prestação dos serviços';
  return `<h3 class="mt8">${rotulo}</h3>${esc(dataPT(f.operacao_em.slice(0,10)))} às ${esc(f.operacao_em.slice(11))}<br>${esc(f.operacao_local||'')}`;
}
function htmlFolha(f){
  const emitido=new Date(f.data_registo).toLocaleString('pt-PT',{timeZone:'Africa/Luanda',dateStyle:'short',timeStyle:'medium'});
  const sw=f.software,e=f.empresa,c=f.cliente,p=f.pagamento,ret=f.retencao_cent||0;
  const campo=(r,v)=>`<div><small>${r}</small><b>${v}</b></div>`;
  const tot=(r,v)=>`<div class="lt"><span>${r}</span><span>${v}</span></div>`;
  const ext=(r,v)=>`<div class="ext"><small>${r}</small>${extensoKz(v)}</div>`;
  const destaque=(r,v)=>`<div class="pagar"><span>${r}</span><span>${kzc(v)}</span></div>`;
  let h=`<div class="m2"><div class="cab"><div class="emp"><div class="lg">${logoHtml(f.logo)}</div><div><h1>${esc(e.nome)}</h1>NIF ${esc(e.nif)}${[e.morada,e.telefone&&'Tel. '+e.telefone,e.email].filter(Boolean).map(x=>'<br>'+esc(x)).join('')}</div></div><div class="tipo"><b>${esc(f.titulo)}</b><strong>${esc(f.documento_no)}</strong><span>${via(f)}</span></div></div>`;
  if(f.contingencia)h+='<p class="aviso"><b>Emitido em contingência, pendente de autorização</b></p>';
  if(!sw.certificado)h+='<p class="aviso">DOCUMENTO SEM VALOR FISCAL: o DH s.fact ainda não foi validado pela AGT.</p>';
  h+=`<div class="datas">${campo('Data de emissão',esc(dataPT(f.data_documento)))}${campo('Emitido em',esc(emitido))}${f.operacao_em?campo(f.tipo==='FA'?'Pagamento antecipado':'Entrega ou prestação',esc(dataPT(f.operacao_em.slice(0,10)))+' às '+esc(f.operacao_em.slice(11))):''}</div>`;
  h+=`<div class="partes"><div class="cli"><small>Cliente</small><b>${esc(c.nome)}</b>NIF ${esc(c.nif)}${c.morada?'<br>'+esc(c.morada):''}${c.pais&&c.pais!=='AO'?'<br>País: '+esc(c.pais):''}${c.telefone?'<br>Tel. '+esc(c.telefone):''}${c.email?'<br>'+esc(c.email):''}</div><div><small>Estabelecimento</small>${esc(f.estabelecimento||'')}${f.operacao_local?'<small>Local da operação</small>'+esc(f.operacao_local):''}${f.referencia?`<small>${f.anulacao?'Anulação':'Rectificação'} do documento</small>${esc(f.referencia)}${f.motivo?'<br>Motivo: '+esc(f.motivo):''}`:''}</div></div>`;
  let esq='',dir='';
  if(f.linhas.length){
    h+='<table><thead><tr><th>Código</th><th>Descrição</th><th class="r">Qtd.</th><th>Un.</th><th class="r">Preço unit.</th><th class="r">IVA</th><th class="r">Total s/ IVA</th></tr></thead><tbody>'+f.linhas.map(l=>`<tr><td>${esc(l.codigo)}</td><td>${esc(l.descricao)}<small>Preço unitário: ${extensoKz(l.preco_unit_cent)}</small></td><td class="r">${fmtQtd(l.quantidade_milesimos)}</td><td>${esc(l.unidade)}</td><td class="r">${kzc(l.preco_unit_cent)}</td><td class="r">${l.taxa_iva_bp===0?'Isento':pct(l.taxa_iva_bp)}</td><td class="r">${kzc(l.valor_linha_cent)}</td></tr>`).join('')+'</tbody></table>';
    const isen=f.impostos.some(i=>i.codigo_isencao);
    esq+=`<table><thead><tr><th>Taxa de IVA</th>${isen?'<th>Motivo de isenção</th>':''}<th class="r">Incidência</th><th class="r">Imposto</th></tr></thead><tbody>${f.impostos.map(i=>`<tr><td>${i.taxa_iva_bp===0?'Isento':pct(i.taxa_iva_bp)} (${esc(i.codigo_iva)})</td>${isen?`<td>${i.codigo_isencao?esc(i.codigo_isencao)+(i.motivo_isencao?' · '+esc(i.motivo_isencao):''):'—'}</td>`:''}<td class="r">${kzc(i.incidencia_cent)}</td><td class="r">${kzc(i.iva_cent)}</td></tr>`).join('')}</tbody></table>`;
    dir+=tot('Total sem IVA',kzc(f.total_sem_iva_cent))+tot('IVA',kzc(f.total_iva_cent))+tot('Total do documento',kzc(f.total_cent))+(ret?tot('Retenção na fonte',kzc(ret)):'')+destaque('A pagar',f.total_cent-ret);
  }
  if(p){
    h+=`<p class="nota">Forma de pagamento: <b>${esc(p.forma)}</b>${p.referencia?' · Referência: '+esc(p.referencia):''}</p><table><thead><tr><th>Documento regularizado</th><th class="r">Valor liquidado</th></tr></thead><tbody>${p.itens.map(i=>`<tr><td>${esc(i.documento_no)}</td><td class="r">${kzc(i.valor_cent)}</td></tr>`).join('')}</tbody></table>`;
    if(!f.linhas.length){
      if(f.impostos.length)h+=`<table><thead><tr><th>Taxa de IVA</th><th class="r">Incidência</th><th class="r">Imposto</th></tr></thead><tbody>${f.impostos.map(i=>`<tr><td>${i.taxa_iva_bp===0?'Isento':pct(i.taxa_iva_bp)} (${esc(i.codigo_iva)})${i.codigo_isencao?'<small>'+esc(i.codigo_isencao)+' · '+esc(i.motivo_isencao||'')+'</small>':''}</td><td class="r">${kzc(i.incidencia_cent)}</td><td class="r">${kzc(i.iva_cent)}</td></tr>`).join('')}</tbody></table><p class="nota">Impostos incluídos no valor liquidado, na proporção de cada factura.</p>`;
      const r=(p.retido_cent||0),cat=(p.cativo_cent||0);
      if(r||cat)dir+=tot('Total liquidado',kzc(f.total_cent))+tot('Retenção na fonte',kzc(r))+tot('IVA cativo',kzc(cat));
      dir+=destaque('Total recebido',f.total_cent-r-cat);
    }
  }
  esq+=ext('Total por extenso',f.total_cent);
  if(ret&&f.linhas.length)esq+=ext('A pagar, por extenso',f.total_cent-ret);
  dir+=linhasTroco(f).map(([a,b])=>tot(a,b)).join('');
  h+=`<div class="fecho"><div>${esq}</div><div>${dir}</div></div>`;
  if(f.repasse)h+='<p class="nota"><strong>Repasse de Despesas</strong></p>';
  const prog=sw.certificado?`Processado por programa validado n.º ${esc(sw.certificado)}: ${esc(sw.nome)} ${esc(sw.versao)}`:`Processado por ${esc(sw.nome)} ${esc(sw.versao)} (por certificar)`;
  h+=`<div class="rodape">${svgQr(f.qr)}<div>${f.codigo_hash?'Código hash: <b>'+esc(f.codigo_hash)+'</b><br>':''}${prog}<br>Valide este documento lendo o código QR ou em quiosqueagt.minfin.gov.ao.</div></div></div>`;
  return h;
}
async function abrirFolha(cmd,id){
  let f;try{f=await inv(cmd,{id})}catch(x){alert(msg(x));return}
  f.origem={recibo:cmd==='folha_recibo',id};
  FOLHA=f;desenharFolha();
  $$('dialog[open]').forEach(d=>d.close());
  $('#pre').hidden=false;
}
$('#pre-fechar').addEventListener('click',()=>{$('#pre').hidden=true});
$('#pre-imprimir').addEventListener('click',async()=>{
  // Regista antes de imprimir; se a janela for cancelada, a seguinte já sai como 2.ª via.
  if(FOLHA&&!FOLHA.origem){
    // Talão vindo do PC principal: a segunda impressão sai como 2.ª via.
    FOLHA.reimpressao=FOLHA.reimpressao||FOLHA.impressa;FOLHA.impressa=true;desenharFolha();
  }else if(FOLHA){
    try{FOLHA.reimpressao=await inv('registar_impressao',FOLHA.origem)}catch(x){alert(msg(x));return}
    desenharFolha();
  }
  ajustarPapel();window.print();
});
$('#dd-imprimir').addEventListener('click',()=>{if(DOC)abrirFolha('folha_documento',DOC.resumo.id)});
let REC_ID=null;
$('#dr-imprimir').addEventListener('click',()=>{if(REC_ID)abrirFolha('folha_recibo',REC_ID)});

// ---------------------------------------------------------------- chave de assinatura
function msgChave(tipo,t){$('#ch-err').hidden=true;$('#ch-ok').hidden=true;if(t){const e=$(tipo==='ok'?'#ch-ok':'#ch-err');e.textContent=t;e.hidden=false}}
async function carregarChave(){
  msgChave();
  let e;try{e=await inv('estado_chave')}catch(x){e={existe:false}}
  $('#ch-estado').value=e.existe?'Chave activa':'Ainda não foi importada';
  $('#ch-bits').value=e.existe?e.bits+' bits':'—';
  $('#ch-data').value=e.existe?e.importada_em:'—';
  $('#ch-imp').value=e.existe?e.impressao_digital:'—';
  $('#ch-testar').disabled=!e.existe;
  if(e.existe&&e.local)msgChave('ok','Chave local: foi criada pelo próprio programa para poder emitir já. Não é a chave registada na AGT, por isso os documentos não têm valor fiscal. Para a AGT, importe a chave verdadeira.');
}
$('#ch-importar').addEventListener('click',()=>abrir('#d-chave'));
$('#ch-ficheiro').addEventListener('change',e=>{
  const f=e.target.files[0];if(!f)return;
  if(f.size>20000){$('#f-chave .err').textContent='Ficheiro demasiado grande para ser uma chave.';$('#f-chave .err').hidden=false;return}
  const r=new FileReader();r.onload=()=>{$('#f-chave').elements.pem.value=String(r.result)};r.readAsText(f);
});
ligar('#f-chave',async(d,f)=>{
  if(!d.pem||!d.pem.trim())throw new Error('Escolha o ficheiro ou cole a chave.');
  await inv('importar_chave',{pem:d.pem});
  f.elements.pem.value='';$('#ch-ficheiro').value='';
  f.closest('dialog').close();await carregarChave();msgChave('ok','Chave importada e verificada.');
});
$('#ch-testar').addEventListener('click',async()=>{
  msgChave();
  try{const r=await inv('testar_assinatura');msgChave('ok',r.ok?'Assinatura de teste criada e verificada com a chave pública.':'Falhou.')}catch(x){msgChave('err',msg(x))}
});

// ---------------------------------------------------------------- certificação do programa
async function carregarCertificado(){
  const f=$('#f-cert');let n=null;
  try{n=await inv('obter_certificado')}catch(x){}
  f.elements.numero.value=n||'';
  let p={nome:null,nif:null};try{p=await inv('obter_produtor')}catch(x){}
  f.elements.produtor_nome.value=p.nome||'';f.elements.produtor_nif.value=p.nif||'';
  const adm=S&&S.papel==='admin';
  f.elements.produtor_nome.disabled=!adm;f.elements.produtor_nif.disabled=!adm;$('#cert-guardar').hidden=!adm;
  f.querySelector('.ok-msg').hidden=true;
  // Produtor fixado na compilação: grava-se sozinho e o formulário deixa de o mostrar.
  if(PRODUTOR.nome&&PRODUTOR.nif){
    if(adm&&(p.nome!==PRODUTOR.nome||p.nif!==PRODUTOR.nif)){try{await inv('guardar_produtor',{nomeProdutor:PRODUTOR.nome,nifProdutor:PRODUTOR.nif})}catch(x){console.error(x)}}
    f.elements.produtor_nome.value=PRODUTOR.nome;f.elements.produtor_nif.value=PRODUTOR.nif;
    f.elements.produtor_nome.closest('.cols2').hidden=true;$('#cert-guardar').hidden=true;
  }
}
ligar('#f-cert',async(d,f)=>{
  const m=f.querySelector('.ok-msg');m.hidden=true;
  const p=await inv('guardar_produtor',{nomeProdutor:d.produtor_nome||null,nifProdutor:d.produtor_nif||null});
  f.elements.produtor_nome.value=p.nome||'';f.elements.produtor_nif.value=p.nif||'';
  m.textContent='Guardado.';m.hidden=false;
});

// ---------------------------------------------------------------- cópias de segurança (passo 11)
function msgCopia(tipo,t){$('#cp-err').hidden=true;$('#cp-ok').hidden=true;if(t){const e=$(tipo==='ok'?'#cp-ok':'#cp-err');e.textContent=t;e.hidden=false}}
async function carregarCopia(){
  msgCopia();
  let e;try{e=await inv('estado_copia')}catch(x){e={ultima:null,dias:null}}
  $('#cp-ultima').value=e.ultima?new Date(e.ultima.replace(' ','T')+'Z').toLocaleString('pt-PT',{timeZone:'Africa/Luanda',dateStyle:'short',timeStyle:'short'}):'Ainda não foi feita nenhuma';
  const av=$('#cp-aviso');
  if(!e.ultima){av.textContent='Ainda não há nenhuma cópia de segurança. Faça uma e guarde-a fora deste computador.';av.hidden=false}
  else if(e.dias>=7){av.textContent='A última cópia tem '+e.dias+' dias. Convém fazer uma nova.';av.hidden=false}
  else av.hidden=true;
}
$('#cp-criar').addEventListener('click',()=>{msgCopia();abrir('#d-copia')});
ligar('#f-copia',async(d,f)=>{
  if(d.senha!==d.senha2)throw new Error('As senhas não coincidem.');
  const destino=await inv('escolher_destino_copia');
  if(!destino)return; // cancelou a escolha do local: a janela fica aberta
  await inv('criar_copia_seguranca',{destino,senha:d.senha});
  f.reset();f.closest('dialog').close();
  await carregarCopia();msgCopia('ok','Cópia criada em '+destino+'. Guarde-a fora deste computador e não perca a senha.');
});
let RS_FICHEIRO=null;
function abrirRestauro(){abrir('#d-restauro');RS_FICHEIRO=null;$('#rs-ficheiro').value=''}
$('#cp-restaurar').addEventListener('click',abrirRestauro);
$('#g-restaurar-setup').addEventListener('click',abrirRestauro);
$('#g-restaurar-erro').addEventListener('click',abrirRestauro);
$('#rs-escolher').addEventListener('click',async()=>{
  const er=$('#f-restauro .err');er.hidden=true;
  try{const p=await inv('escolher_ficheiro_copia');if(p){RS_FICHEIRO=p;$('#rs-ficheiro').value=p}}catch(x){er.textContent=msg(x);er.hidden=false}
});
ligar('#f-restauro',async(d,f)=>{
  if(!RS_FICHEIRO)throw new Error('Escolha primeiro o ficheiro da cópia.');
  if(!d.senha)throw new Error('Escreva a senha da cópia.');
  const senha=d.senha;
  const i=await inv('ver_copia',{origem:RS_FICHEIRO,senha}); // confirma a senha e mostra o que a cópia contém
  const quem=i.empresa?i.empresa+(i.nif?' (NIF '+i.nif+')':''):'uma instalação sem empresa configurada';
  confirmar('Restaurar cópia',`A cópia é de ${quem}. Vai substituir os dados deste computador por estes. Os dados actuais não se apagam: ficam postos de lado na pasta de dados do programa. Depois tem de iniciar sessão com um utilizador da cópia.`,'Restaurar',async()=>{
    const r=await inv('restaurar_copia',{origem:RS_FICHEIRO,senha});
    f.reset();RS_FICHEIRO=null;$('#d-restauro').close();
    S=null;location.hash='#painel';await arrancar();
    alert('Cópia restaurada. Para não repetir números, as séries antigas já não emitem. Antes de facturar, registe séries novas.');
    aviso('Cópia restaurada.'+(r.dados_anteriores?' Os dados anteriores ficaram em '+r.dados_anteriores:''));
  });
});

// ---------------------------------------------------------------- actualizações do programa (passo 11, parte 2)
function msgAct(tipo,t){$('#ac-err').hidden=true;$('#ac-ok').hidden=true;if(t){const e=$(tipo==='ok'?'#ac-ok':'#ac-err');e.textContent=t;e.hidden=false}}
let ACT_NOVA=null;
$('#ac-procurar').addEventListener('click',async()=>{
  const b=$('#ac-procurar');msgAct();$('#ac-instalar').hidden=true;b.disabled=true;
  try{
    const r=await inv('procurar_actualizacao');
    if(!r.configurada)msgAct('err','As actualizações ainda não estão configuradas nesta versão do programa.');
    else if(!r.nova_versao)msgAct('ok','Tem a versão mais recente ('+r.versao_actual+').');
    else{ACT_NOVA=r.nova_versao;$('#ac-instalar').textContent='Instalar a versão '+r.nova_versao+' e reiniciar';$('#ac-instalar').hidden=false;msgAct('ok','Há uma versão nova: '+r.nova_versao+'.'+(r.notas?' '+r.notas:''))}
  }catch(x){msgAct('err',msg(x))}
  b.disabled=false;
});
$('#ac-instalar').addEventListener('click',()=>{
  confirmar('Instalar actualização','O DH s.fact vai descarregar a versão '+ACT_NOVA+', verificar a assinatura, fechar e reiniciar. Termine o que estiver a fazer e confirme que tem uma cópia de segurança recente.','Instalar',async()=>{
    msgAct('ok','A descarregar e a instalar… o programa vai reiniciar.');
    try{await inv('instalar_actualizacao')}catch(x){msgAct('err',msg(x))}
  });
});

// ---------------------------------------------------------------- nova factura
// quantidade com até 3 casas -> milésimos inteiros (NaN se inválida)
function toMilli(s){s=String(s).trim().replace(',','.');if(!/^\d+(\.\d{1,3})?$/.test(s))return NaN;const p=s.split('.');return (+p[0])*1000+(+((p[1]||'')+'000').slice(0,3))}
const fromMilli=m=>{if(m<0)return '-'+fromMilli(-m);const i=Math.floor(m/1000),f=m%1000;return f?i+','+String(f).padStart(3,'0').replace(/0+$/,''):String(i)};
const fmtQtd=m=>(m/1000).toLocaleString('pt-PT',{maximumFractionDigits:3});
function seriesDe(tipo){return SER.filter(s=>s.activa&&s.tipo_documento===tipo&&String(s.estabelecimento_id)===String(ESTSEL))}
function opcoesSerie(){
  const ss=seriesDe($('#n-tipo').value);
  $('#n-serie').innerHTML=ss.length?ss.map(s=>`<option value="${s.id}">${esc(s.tipo_documento)} ${esc(s.codigo)} · ${s.ano}</option>`).join(''):'<option value="">Sem série deste tipo (registe em Definições)</option>';
}
async function prepararNova(){
  try{[CLI,ART]=await Promise.all([inv('listar_clientes',{pesquisa:null,soActivos:true}),inv('listar_artigos',{pesquisa:null,soActivos:true})])}catch(x){CLI=[];ART=[]}
  $('#n-cli').innerHTML='<option value="">Consumidor final (999999999)</option>'+CLI.map(c=>`<option value="${c.id}">${esc(c.nome)} · ${esc(c.nif)}</option>`).join('');
  opcoesSerie();
  $('#n-data').value=new Date(Date.now()+3600000).toISOString().slice(0,10); // hoje em Angola (UTC+1)
  $('#lines').innerHTML='';$('#n-barras').value='';$('#n-barras-msg').textContent='';$('#tr-venda .tr-in').value='';$('#tr-venda').hidden=$('#n-tipo').value!=='FR';novaLinha();calc();
}
$('#n-tipo').addEventListener('change',()=>{opcoesSerie();$('#tr-venda').hidden=$('#n-tipo').value!=='FR'});
function novaLinha(){
  const tr=document.createElement('tr');
  tr.innerHTML=`<td><select class="l-art"><option value="">Escolher artigo…</option>${ART.map(a=>`<option value="${a.id}">${esc(a.codigo)} · ${esc(a.descricao)}</option>`).join('')}</select></td><td><input class="l-qtd" inputmode="decimal" value="1"></td><td><input class="l-pr" readonly tabindex="-1"></td><td><input class="l-desc" inputmode="decimal" placeholder="0" size="4" aria-label="Desconto em %"${S&&S.papel==='admin'?'':' disabled'}></td><td class="l-iva">—</td><td class="r l-tot">—</td><td><button class="lnk2 l-x" title="Remover linha">×</button></td>`;
  $('#lines').append(tr);
}
$('#add').addEventListener('click',()=>{novaLinha()});
$('#lines').addEventListener('change',e=>{
  if(e.target.classList.contains('l-art')){
    const tr=e.target.closest('tr'),a=ART.find(x=>String(x.id)===e.target.value);
    tr.querySelector('.l-pr').value=a?fromCent(a.preco_centimos):'';
    tr.dataset.preco=a?a.preco_centimos:'';tr.dataset.bp=a?a.taxa_iva_bp:'';
    tr.querySelector('.l-iva').textContent=a?(a.taxa_iva_bp===0?'Isento':pct(a.taxa_iva_bp)):'—';
    calc();
  }
});
$('#lines').addEventListener('input',calc);
$('#lines').addEventListener('click',e=>{if(e.target.classList.contains('l-x')){const t=e.target.closest('tr');if($$('#lines tr').length>1)t.remove();calc()}});
// Mesmas regras do Rust: valor da linha truncado e IVA por excesso, ao cêntimo (só para mostrar; o Rust recalcula).
function descontoBp(tr){
  const t=tr.querySelector('.l-desc').value.trim().replace(',','.');
  if(!t)return 0;
  const n=Math.round(Number(t)*100);
  return n>=0&&n<10000?n:null;
}
function calcLinha(tr){
  const q=toMilli(tr.querySelector('.l-qtd').value),p=parseInt(tr.dataset.preco,10),bp=parseInt(tr.dataset.bp,10);
  if(isNaN(q)||q<=0||isNaN(p)||isNaN(bp))return null;
  const d=descontoBp(tr);
  if(d===null)return null;
  const base=Math.floor(q*(p-Math.round(p*d/10000))/1000),i=Math.ceil(base*bp/10000);
  return {q,base,i};
}
function calc(){
  let sub=0,iva=0;
  $$('#lines tr').forEach(tr=>{
    const r=calcLinha(tr),tot=tr.querySelector('.l-tot');
    if(!r){tot.textContent='—';return}
    tot.textContent=kzc(r.base);sub+=r.base;iva+=r.i;
  });
  $('#sub').textContent=kzc(sub);$('#iva').textContent=kzc(iva);$('#tot').textContent=kzc(sub+iva);trocoDe('tr-venda',sub+iva);
}
let PEND=null;
$('#emitir').addEventListener('click',async()=>{
  const linhas=[];let ok=true;
  $$('#lines tr').forEach(tr=>{
    const id=tr.querySelector('.l-art').value;
    if(!id&&tr.querySelector('.l-qtd').value==='1'&&$$('#lines tr').length>1)return; // linha vazia por preencher: ignorada
    const q=toMilli(tr.querySelector('.l-qtd').value);
    if(!id||isNaN(q)||q<=0||descontoBp(tr)===null){ok=false;return}
    linhas.push({artigo_id:+id,quantidade_milesimos:q,desconto_bp:descontoBp(tr)});
  });
  const serie=$('#n-serie').value;
  if(!ok||!linhas.length){alert('Escolha o artigo, uma quantidade válida e um desconto abaixo de 100% em todas as linhas.');return}
  if(!serie){alert('Não há série deste tipo para o estabelecimento escolhido. Registe-a em Definições.');return}
  PEND={tipo:$('#n-tipo').value,serie_id:+serie,data_documento:$('#n-data').value,cliente_id:$('#n-cli').value?+$('#n-cli').value:null,linhas,corrige:CORRIGE,repasse:$('#n-rep').checked,operacao_em:$('#n-op-em').value||null,operacao_local:$('#n-op-local').value.trim()||null};
  const cli=$('#n-cli').selectedOptions[0].textContent;
  $('#em-resumo').textContent=`${$('#n-tipo').selectedOptions[0].textContent} para ${cli}, ${linhas.length} linha(s), total ${$('#tot').textContent}.${CORRIGE?' Corrige o documento rejeitado '+CORRIGE+'.':''}`;
  try{const a=await inv('aviso_relogio');if(a)$('#em-resumo').textContent+=' '+a}catch(x){}
  abrir('#d-emitir');
  $('#em-forma').hidden=PEND.tipo!=='FR';
  $('#em-ret').hidden=PEND.tipo==='NC';
  $('#f-emitir').elements.retencao_tipo.value='';
});
ligar('#f-emitir',async(d,f)=>{
  const entregue=PEND.tipo==='FR'&&/numer|dinheiro|^NU$/i.test(d.forma)?valorEntregue('tr-venda'):null,total=+$('#tr-venda').dataset.total||0;
  const taxaRet=Math.round(parseFloat(String(d.retencao_pct||'').replace(',','.'))*100);
  if(d.retencao_tipo&&!(taxaRet>0&&taxaRet<10000))throw new Error('Indique a taxa de retenção (ex.: 6,5).');
  const r=await inv('emitir_documento',{dados:{...PEND,forma:PEND.tipo==='FR'?d.forma:null,retencao_tipo:d.retencao_tipo||null,retencao_bp:d.retencao_tipo?taxaRet:null}});
  if(entregue!==null&&entregue>=total)TROCO={doc:r.documento_no,entregue};
  if(typeof enviarAposEmitir==='function')enviarAposEmitir();
  f.closest('dialog').close();PEND=null;CORRIGE=null;$('#n-rep').checked=false;
  $('#n-op-em').value='';$('#n-op-local').value='';
  F_DOC='';$$('#doc-filtro .chip').forEach(c=>c.classList.toggle('on',c.dataset.t===''));
  location.hash='#documentos';
  aviso('Documento '+r.documento_no+' emitido.');
  abrirFolha('folha_documento',r.id);
});
let t_aviso;function aviso(t){const e=$('#toast');e.textContent=t;e.hidden=false;clearTimeout(t_aviso);t_aviso=setTimeout(()=>{e.hidden=true},6000)}

// ---------------------------------------------------------------- documentos
let F_DOC='';
$('#doc-filtro').addEventListener('click',e=>{const c=e.target.closest('.chip');if(c){F_DOC=c.dataset.t;carregarDocumentos()}});
const NOME_TIPO={FT:'Factura',FR:'Factura-recibo',FA:'Factura de adiantamento',NC:'Nota de crédito'};
async function carregarDocumentos(){
  let D=[];
  try{D=await inv('listar_documentos',{pesquisa:BUSCA||null,tipo:F_DOC||null})}catch(x){console.error(x)}
  $('#t-docs').innerHTML=D.map(d=>`<tr><td>${esc(d.documento_no)}</td><td>${esc(d.cliente_nome)}<br><span class="sub">${esc(d.cliente_nif)}</span></td><td>${esc(d.data_documento)}</td><td class="r">${kzc(d.total_cent)}</td><td>${estadoDoc(d)}</td><td class="r"><button class="lnk2" data-id="${d.id}">Ver</button></td></tr>`).join('');
  const v=$('#doc-vazio');
  if(D.length){v.hidden=true}else{v.textContent='Ainda não há documentos emitidos.';v.hidden=false}
}
function estadoDoc(d){
  if(d.tipo==='NC')return '<span class="b wn">Crédito sobre '+esc(d.referencia_no)+'</span>';
  if(d.anulado_por)return '<span class="b bd">Anulado ('+esc(d.anulado_por)+')</span>';
  if(d.creditado_cent>0&&(d.tipo==='FR'||d.em_aberto_cent===0))return '<span class="b wn">Devolvido em parte</span>';
  if(d.tipo==='FR')return '<span class="b ok">Pago</span>';
  if(d.em_aberto_cent===0)return '<span class="b ok">Pago</span>';
  if(d.pago_cent>0)return '<span class="b wn">Parcial · falta '+kzc(d.em_aberto_cent)+'</span>';
  return '<span class="b wn">Por receber</span>';
}
let DOC=null;
$('#t-docs').addEventListener('click',async e=>{
  const b=e.target.closest('button');if(!b)return;
  try{DOC=await inv('obter_documento',{id:+b.dataset.id})}catch(x){alert(msg(x));return}
  const r=DOC.resumo;
  $('#dd-titulo').textContent=(NOME_TIPO[r.tipo]||r.tipo)+' '+r.documento_no;
  $('#dd-sub').textContent=`${r.cliente_nome} · NIF ${r.cliente_nif} · ${r.data_documento} · registado em ${DOC.data_registo}`;
  $('#dd-linhas').innerHTML=DOC.linhas.map(l=>`<tr><td>${esc(l.codigo)} · ${esc(l.descricao)}</td><td class="r">${fmtQtd(l.quantidade_milesimos)} ${esc(l.unidade)}</td><td class="r">${kzc(l.preco_unit_cent)}</td><td>${l.taxa_iva_bp===0?'Isento'+(l.codigo_isencao?' ('+esc(l.codigo_isencao)+')':''):pct(l.taxa_iva_bp)}</td><td class="r">${kzc(l.valor_linha_cent)}</td></tr>`).join('');
  $('#dd-sub-t').textContent=kzc(DOC.total_sem_iva_cent);$('#dd-iva').textContent=kzc(DOC.total_iva_cent);$('#dd-tot').textContent=kzc(r.total_cent);
  const nota=$('#dd-nota');
  if(r.tipo==='NC'){nota.textContent='Crédito sobre '+r.referencia_no+'. Motivo: '+(DOC.motivo||'');nota.hidden=false}
  else if(r.anulado_por){nota.textContent='Anulado pela nota de crédito '+r.anulado_por+'.';nota.hidden=false}
  else if(r.creditado_cent>0){nota.textContent='Devolvido em parte: '+kzc(r.creditado_cent)+' em notas de crédito.';nota.hidden=false}
  else nota.hidden=true;
  mostrarConhecimento(r);
  const pg=$('#dd-pago');
  if(r.tipo==='FT'||r.tipo==='FA'){pg.textContent='Recebido: '+kzc(r.pago_cent)+' · Em aberto: '+kzc(r.em_aberto_cent);pg.hidden=!!r.anulado_por}else pg.hidden=true;
  $('#dd-anular').hidden=r.tipo==='NC'||!!r.anulado_por||r.pago_cent>0;
  $('#d-doc').showModal();
});
$('#dd-anular').addEventListener('click',()=>{
  const nc=SER.filter(s=>s.activa&&s.tipo_documento==='NC');
  $('#d-doc').close();
  const f=abrir('#d-anular');
  $('#an-doc').textContent='Documento '+DOC.resumo.documento_no+' · '+kzc(DOC.resumo.total_cent);
  // Vem preenchido com tudo o que resta: sem alterar nada, anula o documento.
  $('#an-linhas').innerHTML=DOC.linhas.map(l=>{const resta=l.quantidade_milesimos-l.creditado_milesimos;
    return resta>0?`<tr><td>${esc(l.codigo)} · ${esc(l.descricao)}</td><td class="r">${fmtQtd(resta)} ${esc(l.unidade)}</td><td class="r"><input data-linha="${l.numero_linha}" value="${fromMilli(resta)}" inputmode="decimal" autocomplete="off" size="7" aria-label="Quantidade a devolver"></td></tr>`:''}).join('');
  $('#an-serie').innerHTML=nc.length?nc.map(s=>`<option value="${s.id}">${esc(s.tipo_documento)} ${esc(s.codigo)} · ${s.ano} · ${esc(s.estabelecimento)}</option>`).join(''):'<option value="">Sem série NC (registe em Definições)</option>';
  f.elements.motivo.focus();
});
ligar('#f-anular',async(d,f)=>{
  if(!d.serie_id)throw new Error('Registe primeiro uma série do tipo NC em Definições.');
  const linhas=[...f.querySelectorAll('[data-linha]')].map(i=>{
    const t=i.value.trim(),q=t===''||t==='0'?0:toMilli(t);
    if(isNaN(q)||q<0)throw new Error('Quantidade inválida.');
    return{numero_linha:+i.dataset.linha,quantidade_milesimos:q};
  });
  const r=await inv('anular_documento',{id:DOC.resumo.id,serieId:+d.serie_id,motivo:d.motivo,linhas});
  if(typeof enviarAposEmitir==='function')enviarAposEmitir();
  f.closest('dialog').close();carregarDocumentos();aviso('Nota de crédito '+r.documento_no+' emitida.');
});

arrancar();

let CONH_ID=null;
async function mostrarConhecimento(r){
  const cx=$('#dd-conh');cx.hidden=true;CONH_ID=r.tipo==='NC'?r.id:null;
  if(!CONH_ID)return;
  const id=CONH_ID,c=await inv('obter_conhecimento',{id});
  if(id!==CONH_ID)return; // entretanto abriu-se outro documento
  $('#dd-conh-t').textContent=c?`Cliente tomou conhecimento em ${dataPT(c.data)}: ${c.recebido_por} (${c.forma}).`:'O conhecimento do cliente ainda não está registado.';
  $('#f-conh').hidden=!!c;cx.hidden=false;
}
$('#f-conh').addEventListener('submit',async e=>{
  e.preventDefault();
  const f=e.target.elements;
  try{
    await inv('registar_conhecimento',{id:CONH_ID,data:f.data.value,recebidoPor:f.recebido.value,forma:f.forma.value});
    e.target.reset();await mostrarConhecimento({tipo:'NC',id:CONH_ID});
  }catch(x){aviso(msg(x))}
});

async function mostrarCopiaExterna(){
  try{
    const e=await inv('estado_copia_externa');
    $('#ce-pasta').value=e.pasta;
    $('#ce-msg').textContent=e.erro?'A última cópia falhou: '+e.erro:(e.pasta?'Cópia diária ligada.':'Cópia diária desligada.');
  }catch(x){} // só o administrador vê este estado
}
window.addEventListener('hashchange',mostrarCopiaExterna);
$('#ce-escolher').addEventListener('click',async()=>{const p=await inv('escolher_pasta_copia');if(p)$('#ce-pasta').value=p});
const gravarCopiaExterna=async(pasta,senha)=>{
  try{await inv('guardar_copia_externa',{pasta,senha});$('#ce-senha').value='';await mostrarCopiaExterna();aviso('Guardado.')}catch(x){aviso(msg(x))}
};
$('#ce-guardar').addEventListener('click',()=>gravarCopiaExterna($('#ce-pasta').value,$('#ce-senha').value));
$('#ce-desligar').addEventListener('click',()=>gravarCopiaExterna('',''));

setTimeout(async()=>{
  try{const p=await inv('estado_integridade');if(p)alert('ATENÇÃO: '+p+'. A emissão está parada. Restaure uma cópia de segurança ou contacte o produtor.')}catch(x){}
},3000);
