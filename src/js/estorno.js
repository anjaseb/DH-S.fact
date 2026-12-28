'use strict';
// Estorno de um recibo (administrador). Pede um segundo clique para confirmar.
const bEstorno=$('#dr-estornar');
let estornoConfirmado=0;
function reporEstorno(){estornoConfirmado=0;bEstorno.textContent='Estornar recibo';$('#dr-msg').textContent='';$('#dr-motivo').value=''}
$('#d-rec').addEventListener('close',reporEstorno);
bEstorno.addEventListener('click',async()=>{
  if(!REC_ID||!$('#dr-motivo').value.trim()){$('#dr-msg').textContent='Indique o motivo do estorno.';return}
  if(estornoConfirmado!==REC_ID){estornoConfirmado=REC_ID;bEstorno.textContent='Confirmar estorno';$('#dr-msg').textContent='O valor volta a ficar em dívida. Carregue outra vez para confirmar.';return}
  bEstorno.disabled=true;
  try{await inv('estornar_recibo',{id:REC_ID,motivo:$('#dr-motivo').value});$('#d-rec').close();aviso('Recibo estornado.');await carregar()}
  catch(x){$('#dr-msg').textContent=msg(x)}
  bEstorno.disabled=false;
});
