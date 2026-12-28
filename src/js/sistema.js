'use strict';
// Botão do administrador para abrir e fechar o sistema aos balconistas.
let sistemaAberto=false;
function mostrarSistema(){$('#sistema').textContent=sistemaAberto?'Sistema aberto · Fechar':'Sistema fechado · Abrir'}
async function carregarSistema(){
  if(!TAURI||!S||S.papel!=='admin'){$('#sistema').hidden=true;return}
  try{sistemaAberto=await inv('estado_sistema');mostrarSistema()}catch(x){aviso(msg(x))}
}
$('#sistema').addEventListener('click',async()=>{
  try{await inv('definir_sistema',{abrir:!sistemaAberto});sistemaAberto=!sistemaAberto;mostrarSistema();
    aviso(sistemaAberto?'Sistema aberto. Os balconistas já podem entrar.':'Sistema fechado para os balconistas.')}
  catch(x){aviso(msg(x))}
});

// Nome deste dispositivo e último envio online, sempre visíveis no topo.
let nomeDispositivo='';
async function mostrarDispositivo(){
  const b=$('#dispositivo');
  if(!TAURI||!S){b.hidden=true;return}
  try{
    const d=await inv('obter_dispositivo');
    nomeDispositivo=d.nome;
    b.textContent=d.nome+' · '+(d.ultimo_envio?'Online: '+d.ultimo_envio.slice(8,10)+'/'+d.ultimo_envio.slice(5,7)+' '+d.ultimo_envio.slice(11,16):'Só neste PC');
    b.hidden=false;
  }catch(x){b.hidden=true}
}
$('#dispositivo').addEventListener('click',()=>{
  if(!S||S.papel!=='admin')return;
  $('#disp-nome').value=nomeDispositivo;$('#d-disp').returnValue='';$('#d-disp').showModal();
});
$('#d-disp').addEventListener('close',async()=>{
  if($('#d-disp').returnValue!=='guardar')return;
  try{await inv('guardar_dispositivo',{nome:$('#disp-nome').value});await mostrarDispositivo()}
  catch(x){aviso(msg(x))}
});
