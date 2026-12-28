// Passo 6: devolução parcial sem nota de crédito parcial: anula-se o documento e
// copiam-se as linhas para uma nova factura, onde se ajustam as quantidades.
let COPIA=null,A_CORRIGIR=null,CORRIGE=null;
$('#dd-copiar').addEventListener('click',()=>{
  if(!DOC)return;
  COPIA=DOC;$('#d-doc').close();
  if(location.hash==='#nova')prepararNova();else location.hash='#nova';
});
// prepararNova (dados.js) carrega clientes e artigos; a cópia faz-se depois de ela acabar.
const prepararNovaBase=prepararNova;
prepararNova=async function(){
  const d=COPIA;COPIA=null;
  CORRIGE=A_CORRIGIR;A_CORRIGIR=null;
  await prepararNovaBase();
  if(!d)return;
  const r=d.resumo,faltam=[];
  if(r.tipo!=='NC'){$('#n-tipo').value=r.tipo;$('#n-tipo').dispatchEvent(new Event('change',{bubbles:true}))}
  const cli=[...$('#n-cli').options].find(o=>o.value&&o.textContent.endsWith('· '+r.cliente_nif));
  if(cli)$('#n-cli').value=cli.value;
  $('#lines').innerHTML='';
  d.linhas.forEach(l=>{
    const a=ART.find(x=>x.codigo===l.codigo);
    if(!a){faltam.push(l.codigo);return}
    novaLinha();
    const tr=$('#lines').lastElementChild,s=tr.querySelector('.l-art'),q=tr.querySelector('.l-qtd');
    s.value=String(a.id);s.dispatchEvent(new Event('change',{bubbles:true}));
    q.value=fromMilli(l.quantidade_milesimos);q.dispatchEvent(new Event('input',{bubbles:true}));
  });
  aviso((CORRIGE?'Vai corrigir '+CORRIGE+'. Corrija o que a AGT recusou e emita.':'Linhas copiadas com os preços actuais. Ajuste as quantidades.')+(faltam.length?' Artigos inactivos não copiados: '+faltam.join(', '):''));
};
