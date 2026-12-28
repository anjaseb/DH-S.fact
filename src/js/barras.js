// Passo 6 (parte): leitor de código de barras. O leitor USB escreve o código e carrega em Enter.
$('#n-barras').addEventListener('keydown',e=>{
  if(e.key!=='Enter')return;
  e.preventDefault();
  const c=e.target.value.trim().toLowerCase(),m=$('#n-barras-msg');
  e.target.value='';
  if(!c)return;
  const a=ART.find(x=>String(x.codigo).trim().toLowerCase()===c);
  if(!a){m.textContent='Não há artigo activo com o código '+c+'.';return}
  const linhas=Array.from($$('#lines tr'));
  let tr=linhas.find(t=>t.querySelector('.l-art').value===String(a.id));
  if(tr){
    // Mesmo artigo lido outra vez: soma 1 à quantidade.
    const q=toMilli(tr.querySelector('.l-qtd').value);
    tr.querySelector('.l-qtd').value=fromMilli((isNaN(q)?0:q)+1000);
    calc();
  }else{
    tr=linhas.find(t=>!t.querySelector('.l-art').value);
    if(!tr){novaLinha();tr=$('#lines').lastElementChild}
    tr.querySelector('.l-qtd').value='1';
    const s=tr.querySelector('.l-art');s.value=String(a.id);
    s.dispatchEvent(new Event('change',{bubbles:true}));
  }
  m.textContent='Adicionado: '+a.descricao;
});
