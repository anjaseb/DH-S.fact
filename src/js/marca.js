'use strict';
// Marca do programa: monograma DH e logótipo da empresa (Definições e topo das facturas).
// Usa o que dados.js define: $, esc, inv, msg, aviso, TAURI, S.

// Logótipo por omissão (sem a linha «Comércio Geral…»).
const LOGO_DH='<img src="img/logo-doc.png" alt="DH">';

// O logótipo da empresa (endereço data:) ou, se não houver, o monograma.
function logoHtml(logo){
  if(logo&&/^data:image\/(png|jpeg);base64,[A-Za-z0-9+\/=]+$/.test(logo))return `<img src="${esc(logo)}" alt="Logótipo">`;
  return LOGO_DH;
}

function msgLogo(t){const e=$('#logo-err');e.hidden=!t;if(t)e.textContent=t}
async function carregarLogo(){
  if(!TAURI)return;
  msgLogo('');
  let l=null;try{l=await inv('obter_logo')}catch(x){}
  $('#logo-prev').innerHTML=logoHtml(l);
  const adm=!!(S&&S.papel==='admin');
  $('#logo-ficheiro').disabled=!adm;
  $('#logo-remover').hidden=!adm||!l;
}
$('#logo-ficheiro').addEventListener('change',ev=>{
  const f=ev.target.files[0];if(!f)return;
  if(!/^image\/(png|jpeg)$/.test(f.type)){msgLogo('Escolha uma imagem PNG ou JPEG.');return}
  if(f.size>400000){msgLogo('A imagem é demasiado grande (máximo 400 KB).');return}
  msgLogo('');
  const r=new FileReader();
  r.onload=async()=>{
    try{await inv('guardar_logo',{dados:String(r.result)});await carregarLogo();aviso('Logótipo guardado.')}
    catch(x){msgLogo(msg(x))}
  };
  r.readAsDataURL(f);
});
$('#logo-remover').addEventListener('click',async()=>{
  try{await inv('guardar_logo',{dados:null});await carregarLogo();aviso('Voltou o monograma DH.')}
  catch(x){msgLogo(msg(x))}
});
