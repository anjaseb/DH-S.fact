// Passo 11.1: acesso online (só o administrador).
(()=>{
  const f=$('#f-online'),m=$('#on-msg');
  async function carregar(){
    if(!(S&&S.papel==='admin'&&TAURI))return;
    try{
      const e=await inv('estado_online');
      f.elements.url.value=PRODUTOR.supabaseUrl||e.url;f.elements.publica.value=PRODUTOR.supabasePublica||e.publica;
      if(PRODUTOR.supabaseUrl&&PRODUTOR.supabasePublica)['url','publica'].forEach(k=>{f.elements[k].closest('label').hidden=true});f.elements.chave.value='';f.elements.auto.checked=e.auto;
      f.elements.chave.placeholder=e.tem_chave?'Guardada. Escreva só para trocar.':'';
      m.textContent=(e.ultimo?'Último envio: '+e.ultimo:'Ainda não houve envios.')+(e.erro?' · A última tentativa falhou: '+e.erro:'');
    }catch(x){m.textContent=msg(x)}
  }
  addEventListener('hashchange',()=>{if(location.hash==='#definicoes')carregar()});
  f.addEventListener('submit',async e=>{
    e.preventDefault();
    try{await inv('guardar_online',{...Object.fromEntries(new FormData(f)),auto:f.elements.auto.checked});aviso('Ligação guardada.');await carregar()}catch(x){aviso(msg(x))}
  });
  $('#on-enviar').addEventListener('click',async e=>{
    const b=e.target;b.disabled=true;m.textContent='A enviar…';
    try{await inv('sincronizar_online');aviso('Dados enviados.');await carregar();await mostrarDispositivo()}catch(x){m.textContent=msg(x)}
    b.disabled=false;
  });
})();
