'use strict';
// Escolha e aviso do modo de experiência. Mudar de modo reinicia o programa.
(async()=>{
  if(!TAURI)return;
  const exp=await inv('modo_experiencia'),barra=document.createElement('div'),b=document.createElement('button'),nota=document.createElement('span');
  barra.id='barra-modo';b.type='button';b.className='btn';
  nota.textContent=exp?'MODO DE EXPERIÊNCIA · sem valor fiscal ':'Modo real ';
  b.textContent=exp?'Passar ao modo real':'Experimentar sem valor fiscal';
  let confirmar=false;
  b.onclick=async()=>{
    if(!confirmar){confirmar=true;b.textContent='Confirmar (o programa reinicia)';return}
    try{await inv('mudar_modo',{ligar:!exp})}catch(x){confirmar=false;nota.textContent=msg(x)+' '}
  };
  if(exp)document.body.dataset.exp='1';
  barra.append(nota,b);document.body.append(barra);
})();
