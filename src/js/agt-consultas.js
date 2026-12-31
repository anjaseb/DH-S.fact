'use strict';
// Consultar uma factura na AGT e confirmar ou rejeitar uma compra (ver agt_consultas.rs).
for(const [botao,dialogo] of [['#agt-consultar','#d-consultar'],['#agt-validar','#d-validar']]){
  $(botao).addEventListener('click',()=>{
    const f=abrir(dialogo);
    f.querySelector('.resposta-agt').hidden=true;
  });
}
function mostrarRespostaAgt(f,texto){
  const p=f.querySelector('.resposta-agt');
  p.textContent=texto;p.hidden=false;
}
ligar('#f-consultar',async(d,f)=>{
  f.querySelector('.resposta-agt').hidden=true;
  mostrarRespostaAgt(f,await inv('consultar_factura_agt',{documentoNo:d.documento_no||''}));
});
ligar('#f-validar',async(d,f)=>{
  f.querySelector('.resposta-agt').hidden=true;
  mostrarRespostaAgt(f,await inv('validar_documento_agt',{documentoNo:d.documento_no||'',accao:d.accao,percentagem:d.percentagem||null,naoDedutivel:d.nao_dedutivel||null}));
});
