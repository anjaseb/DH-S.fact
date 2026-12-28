// Primeira utilização no modo real: chave do cliente, estabelecimentos e séries, a partir do Painel.
async function passosIniciais(){
  const caixa=$('#inicio');
  caixa.hidden=true;
  if(!(TAURI&&S&&S.papel==='admin'))return;
  try{
    if(await inv('modo_experiencia'))return;
    const [chave,ests,sers]=await Promise.all([inv('estado_chave'),inv('listar_estabelecimentos'),inv('listar_series')]);
    const temChave=chave.existe&&!chave.local,act=ests.filter(e=>e.activo),falta=seriesEmFalta(ests,sers,hojeAO());
    if(temChave&&act.length&&!falta.length)return;
    const passo=(feito,titulo,texto,botao)=>`<li><span><strong>${titulo}</strong> <span class="b ${feito?'ok':'wn'}">${feito?'Feito':'Por fazer'}</span></span><p>${texto}</p>${botao}</li>`;
    const b=(id,t)=>`<button class="btn" type="button" data-passo="${id}">${t}</button>`;
    $('#inicio-passos').innerHTML=
      passo(temChave,'1. Chave de assinatura','A chave que a AGT entregou a esta empresa.',b('chave',temChave?'Substituir chave':'Importar chave'))+
      passo(act.length>0,'2. Estabelecimentos',act.length?'Registados: '+act.map(e=>esc(e.nome)).join(', ')+'. Confirme que estão todos.':'Registe pelo menos um.',b('est','Adicionar estabelecimento'))+
      passo(act.length>0&&!falta.length,'3. Séries',falta.length?'Peça-as à AGT: '+falta.map(f=>esc(f.estabelecimento)+' ('+f.tipos.join(', ')+')').join('; ')+'.':'Peça-as à AGT para cada estabelecimento.',b('series','Ir para as séries'));
    caixa.hidden=false;
  }catch(x){console.error(x)}
}
$('#inicio-passos').addEventListener('click',e=>{
  const p=e.target.closest('[data-passo]')?.dataset.passo;
  if(p==='chave')abrir('#d-chave');
  else if(p==='est')abrir('#d-est');
  else if(p==='series')location.hash='#definicoes';
});
// Depois de gravar num destes diálogos, o quadro actualiza-se.
['#d-chave','#d-est'].forEach(d=>$(d).addEventListener('close',()=>{if((location.hash||'#painel')==='#painel')carregarPainel()}));

$('#aj-manual').addEventListener('click',async()=>{try{await inv('abrir_manual')}catch(x){aviso(String(x))}});
