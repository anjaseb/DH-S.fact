'use strict';
// Modo de contingência: o administrador liga e desliga; todos vêem quando está ligado.
let contingenciaLigada=false,contingenciaConfirmar=false;
async function mostrarContingencia(){
  const b=$('#contingencia');
  if(!TAURI||!S){b.hidden=true;return}
  try{
    contingenciaLigada=await inv('estado_contingencia');contingenciaConfirmar=false;
    b.textContent=contingenciaLigada?'CONTINGÊNCIA LIGADA':'Contingência';
    b.classList.toggle('pri',contingenciaLigada);
    b.hidden=!contingenciaLigada&&S.papel!=='admin';
  }catch(x){b.hidden=true}
}
$('#contingencia').addEventListener('click',async()=>{
  if(!S||S.papel!=='admin')return;
  if(!contingenciaConfirmar){
    contingenciaConfirmar=true;
    $('#contingencia').textContent=contingenciaLigada?'Confirmar: desligar':'Confirmar: ligar';
    aviso(contingenciaLigada?'Depois de desligar, envie os documentos pendentes à AGT.':'Use só sem ligação à AGT, e informe a AGT.');
    return;
  }
  try{await inv('definir_contingencia',{ligar:!contingenciaLigada});await mostrarContingencia();SER=await inv('listar_series')}catch(x){aviso(msg(x))}
});
