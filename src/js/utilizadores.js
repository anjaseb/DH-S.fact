// Passo 3 da fase DH s.fact: gestão de utilizadores (só o administrador).
let UTI=[],U_ID=null;
async function carregarUtilizadores(){
  if(!(S&&S.papel==='admin'&&TAURI))return;
  try{UTI=await inv('listar_utilizadores')}catch(x){return aviso(String(x))}
  $('#t-uti').innerHTML=UTI.map(u=>`<tr><td>${esc(u.nome)}</td><td>${esc(u.utilizador)}</td><td>${u.papel==='admin'?'Administrador':'Balconista'}</td><td>${u.activo?'Activo':'Desactivado'}</td><td><button class="btn" data-senha="${u.id}">Mudar senha</button> ${u.id===S.id?'':`<button class="btn" data-estado="${u.id}">${u.activo?'Desactivar':'Activar'}</button>`}</td></tr>`).join('');
}
// No plano grátis há um máximo de utilizadores activos (definido no ficheiro .mjs).
async function cabeMaisUm(){
  const max=window.LIMITE_UTILIZADORES;
  if(!max||UTI.filter(u=>u.activo).length<max||await temPlanoPago())return true;
  aviso(`O plano grátis permite ${max} utilizador(es) activo(s). Desactive um ou renove no menu Planos.`);
  return false;
}
async function accaoUti(cmd,args,ok){try{await inv(cmd,args);aviso(ok);await carregarUtilizadores();return true}catch(x){aviso(String(x));return false}}
addEventListener('hashchange',()=>{$('#u-senha').hidden=true;if(location.hash==='#administracao')carregarUtilizadores()});
document.addEventListener('submit',async e=>{
  const f=e.target;if(f.id!=='u-form'&&f.id!=='u-senha')return;
  e.preventDefault();const d=Object.fromEntries(new FormData(f));
  if(f.id==='u-form'&&!await cabeMaisUm())return;
  const feito=f.id==='u-form'?await accaoUti('criar_utilizador',d,'Utilizador criado.'):await accaoUti('redefinir_senha',{id:U_ID,senha:d.senha},'Senha alterada.');
  if(feito){f.reset();if(f.id==='u-senha')f.hidden=true}
});
document.addEventListener('click',async e=>{
  const b=e.target.closest('#t-uti button');if(!b)return;
  const u=UTI.find(x=>x.id===+(b.dataset.senha||b.dataset.estado));
  if(b.dataset.estado){
    if(!u.activo&&!await cabeMaisUm())return;
    return accaoUti('alterar_estado_utilizador',{id:u.id,activo:!u.activo},'Estado alterado.');
  }
  U_ID=u.id;$('#u-quem').textContent='Nova senha de '+u.nome;$('#u-senha').hidden=false;
});

$('#aud-ver').addEventListener('click',async()=>{
  try{
    const l=await inv('listar_auditoria');
    $('#q-aud').innerHTML=l.length?l.map(r=>`<li><strong>${esc(r.accao)}</strong><p>${esc(r.detalhe)}</p><p>${esc(r.momento)}${r.utilizador?' · '+esc(r.utilizador):''}</p></li>`).join(''):'<li><p>Ainda não há registos.</p></li>';
  }catch(x){aviso(msg(x))}
});
