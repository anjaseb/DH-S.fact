'use strict';
// Validade dos produtos: vencidos primeiro; avisa com 30 dias de antecedência.
async function listarValidades(){
  const lista=await inv('listar_validades'),admin=S&&S.papel==='admin';
  $('#val-lista').replaceChildren(...lista.map(v=>{
    const p=document.createElement('p');
    const estado=v.dias<0?'VENCIDO':v.dias===0?'Vence hoje':v.dias<=30?'Vence em '+v.dias+' dia(s)':'Em dia';
    p.textContent=v.artigo+' · '+v.data.split('-').reverse().join('/')+' · '+estado+' ';
    if(v.dias<=30)p.style.fontWeight='700';
    if(admin){
      const b=document.createElement('button');b.type='button';b.className='btn';b.textContent='Remover';
      b.onclick=async()=>{try{await inv('remover_validade',{id:v.id});await listarValidades()}catch(x){$('#val-nota').textContent=msg(x)}};
      p.append(b);
    }
    return p;
  }));
  $('#val-nota').textContent=lista.length?'':'Ainda não há validades registadas.';
}
$('#validades').addEventListener('click',async()=>{
  if(!TAURI||!S)return;
  try{
    $('#val-art').replaceChildren(...(await inv('listar_artigos',{pesquisa:null,soActivos:true})).map(a=>new Option(a.codigo+' · '+a.descricao,a.id)));
    await listarValidades();$('#d-val').showModal();
  }catch(x){aviso(msg(x))}
});
$('#val-juntar').addEventListener('click',async()=>{
  try{await inv('juntar_validade',{artigo:Number($('#val-art').value),data:$('#val-data').value});$('#val-data').value='';await listarValidades()}
  catch(x){$('#val-nota').textContent=msg(x)}
});
