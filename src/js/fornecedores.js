// Passo 4 (parte): fornecedores (só o administrador).
let FORN=[],FO_ID=null;
async function carregarFornecedores(){
  if(!(S&&S.papel==='admin'&&TAURI))return;
  try{FORN=await inv('listar_fornecedores')}catch(x){return aviso(msg(x))}
  $('#t-forn').innerHTML=FORN.map(f=>`<tr><td>${esc(f.nome)}</td><td>${esc(f.nif)}</td><td>${esc(f.telefone)}</td><td>${f.activo?'Activo':'Desactivado'}</td><td class="r"><button class="lnk2" data-editar="${f.id}">Editar</button> <button class="lnk2" data-estado="${f.id}">${f.activo?'Desactivar':'Activar'}</button></td></tr>`).join('');
}
addEventListener('hashchange',()=>{if(location.hash==='#fornecedores'){$('#fo-form').reset();carregarFornecedores()}});
$('#fo-form').addEventListener('reset',()=>{FO_ID=null;$('#fo-titulo').textContent='Novo fornecedor'});
$('#fo-form').addEventListener('submit',async e=>{
  e.preventDefault();const f=e.target,d=Object.fromEntries(new FormData(f));
  try{await inv('guardar_fornecedor',{id:FO_ID,...d});f.reset();aviso('Fornecedor guardado.');await carregarFornecedores()}catch(x){aviso(msg(x))}
});
$('#t-forn').addEventListener('click',async e=>{
  const b=e.target.closest('button');if(!b)return;
  const o=FORN.find(x=>x.id===+(b.dataset.editar||b.dataset.estado));
  if(b.dataset.editar){
    const f=$('#fo-form').elements;FO_ID=o.id;
    ['nome','nif','morada','telefone'].forEach(k=>f[k].value=o[k]);
    $('#fo-titulo').textContent='Editar fornecedor';f.nome.focus();return;
  }
  try{await inv('alterar_estado_fornecedor',{id:o.id,activo:!o.activo});await carregarFornecedores()}catch(x){aviso(msg(x))}
});
