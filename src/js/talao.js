// Passo 2 da fase DH s.fact: talão de 80 e 58 mm, e troco (no ecrã e na factura-recibo impressa; não é gravado).
let FOLHA=null;
// Troco da venda acabada de emitir: fica só em memória, até fechar o programa.
let TROCO=null;
const linhasTroco=f=>TROCO&&TROCO.doc===f.documento_no?[['Entregue',kzc(TROCO.entregue)],['Troco',kzc(TROCO.entregue-f.total_cent+(f.retencao_cent||0))]]:[];
const formato=()=>$('#pre-formato').value||'a4';
// Formatos de folha inteira (o resto são talões térmicos).
const FOLHAS={a4:'A4',a5:'A5',carta:'letter'};
try{$('#pre-formato').value=localStorage.getItem('formato')||'a4'}catch(x){}
function desenharFolha(){
  const t=formato();
  $('#folha').className=FOLHAS[t]?'folha '+t:'folha talao t'+t;
  $('#folha').innerHTML=FOLHAS[t]?htmlFolha(FOLHA):htmlTalao(FOLHA);
}
$('#pre-formato').addEventListener('change',()=>{try{localStorage.setItem('formato',formato())}catch(x){}if(FOLHA)desenharFolha()});
const via=f=>f.reimpressao?'2.ª via, em conformidade com a original':'Original';
const par=(a,b,c='')=>`<div class="lin ${c}"><span>${a}</span><span>${b}</span></div>`;
function htmlTalao(f){
  const sw=f.software,e=f.empresa,taxa=bp=>bp===0?'Isento':pct(bp);
  let h=`<div class="c">${logoHtml(f.logo)}<b>${esc(e.nome)}</b><br>NIF ${esc(e.nif)}${e.morada?'<br>'+esc(e.morada):''}${e.telefone?'<br>Tel. '+esc(e.telefone):''}<br>${esc(f.estabelecimento||'')}</div><hr><div class="c"><b>${esc(f.titulo)}</b><br>${via(f)}<br>${esc(f.documento_no)}<br>Data: ${esc(dataPT(f.data_documento))}<br>Emitido em ${esc(new Date(f.data_registo).toLocaleString('pt-PT',{timeZone:'Africa/Luanda'}))}${htmlOperacao(f)}</div>`;
  h+=(f.contingencia?'<p class="aviso c"><b>Emitido em contingência, pendente de autorização</b></p>':'');
  if(!sw.certificado)h+='<p class="c"><b>DOCUMENTO SEM VALOR FISCAL</b></p>';
  h+='<hr>'+blocoEntidade(f.cliente,'Cliente');
  if(f.repasse)h+='<p><strong>Repasse de Despesas</strong></p>';
  if(f.referencia)h+='<p>'+(f.anulacao?'Anulação':'Rectificação')+' do documento: '+esc(f.referencia)+(f.motivo?'<br>Motivo: '+esc(f.motivo):'')+'</p>';
  if(f.linhas.length){
    h+='<hr>'+f.linhas.map(l=>`<div>${esc(l.descricao)}</div>`+par(`${fmtQtd(l.quantidade_milesimos)} ${esc(l.unidade)} x ${kzc(l.preco_unit_cent)} (${taxa(l.taxa_iva_bp)})`,kzc(l.valor_linha_cent))+`<div>Preço unitário: ${extensoKz(l.preco_unit_cent)}</div>`).join('');
    h+='<hr>'+f.impostos.map(i=>par(`IVA ${taxa(i.taxa_iva_bp)} · Incidência ${kzc(i.incidencia_cent)}`,kzc(i.iva_cent))+(i.codigo_isencao?`<div>${esc(i.codigo_isencao)} ${esc(i.motivo_isencao||'')}</div>`:'')).join('');
    h+=par('Total sem IVA',kzc(f.total_sem_iva_cent))+par('IVA',kzc(f.total_iva_cent))+par('TOTAL',kzc(f.total_cent),'g');
    if(f.retencao_cent)h+=par('Retenção na fonte',kzc(f.retencao_cent))+par('A pagar',kzc(f.total_cent-f.retencao_cent),'g');
  }
  if(!f.linhas.length&&f.impostos.length)h+='<hr>'+f.impostos.map(i=>par(`IVA ${taxa(i.taxa_iva_bp)} · Incidência ${kzc(i.incidencia_cent)}`,kzc(i.iva_cent))).join('');
  h+='<p>Total por extenso: '+extensoKz(f.total_cent)+'</p>';
  if(f.pagamento){
    const p=f.pagamento;
    h+='<hr><div>Pagamento: '+esc(p.forma)+(p.referencia?' · '+esc(p.referencia):'')+'</div>'+p.itens.map(i=>par(esc(i.documento_no),kzc(i.valor_cent))).join('')+(p.retido_cent?par('Retenção na fonte',kzc(p.retido_cent)):'')+(p.cativo_cent?par('IVA cativo',kzc(p.cativo_cent)):'')+par('Total recebido',kzc(f.total_cent-p.retido_cent-p.cativo_cent),'g');
  }
  h+=linhasTroco(f).map(([a,b])=>par(a,b)).join('');
  return h+`<hr><div class="c">${svgQr(f.qr)}<br>${f.codigo_hash?'Código hash: <b>'+esc(f.codigo_hash)+'</b><br>':''}${esc(sw.nome)} ${esc(sw.versao)}${sw.certificado?' · Certificação AGT n.º '+esc(sw.certificado):''}<br>Valide em quiosqueagt.minfin.gov.ao</div>`;
}
// O tamanho da página segue o formato; no talão, a altura segue o conteúdo.
// Folha de estilo criada em código: um elemento <style> seria bloqueado pela CSP da aplicação.
const PAPEL=new CSSStyleSheet();document.adoptedStyleSheets=[...document.adoptedStyleSheets,PAPEL];
function ajustarPapel(){
  const t=formato();
  if(FOLHAS[t]){PAPEL.replaceSync(`@media print{@page{size:${FOLHAS[t]};margin:0}}`);return}
  // Talão numa folha A5: fica a um lado, e o outro lado serve para o talão seguinte.
  if(t==='a5e'||t==='a5d'){PAPEL.replaceSync('@media print{@page{size:A5 portrait;margin:0}}');return}
  const alt=Math.max(+t+10,Math.ceil($('#folha').scrollHeight*25.4/96)+8);
  PAPEL.replaceSync(`@media print{@page{size:${t}mm ${alt}mm;margin:0}}`);
}
// Troco: aceita 5000, 5 000,50 ou 5.000
function valorEntregue(id){
  const v=$('#'+id+' .tr-in').value.replace(/\s/g,'').replace(/\.(?=\d{3}(\D|$))/g,'').replace(',','.');
  return /^\d+(\.\d{1,2})?$/.test(v)?Math.round(v*100):null;
}
function trocoDe(id,total){
  const caixa=$('#'+id);caixa.dataset.total=total;
  const c=valorEntregue(id),o=caixa.querySelector('.tr-out');
  if(c===null){o.textContent=caixa.querySelector('.tr-in').value.trim()?'Valor inválido.':'';return}
  const d=c-total;
  o.textContent=d<0?'Falta: '+kzc(-d):'Troco: '+kzc(d);
}
document.addEventListener('input',e=>{if(e.target.classList.contains('tr-in')){const c=e.target.closest('.troco');trocoDe(c.id,+c.dataset.total||0)}});
$('#d-pag').addEventListener('close',()=>{$('#tr-pag .tr-in').value='';$('#tr-pag .tr-out').textContent=''});

// A mesma escolha ao lado de "Emitir factura": as duas listas ficam sempre iguais.
(()=>{
  const junto=$('#emitir-formato'),pre=$('#pre-formato');
  junto.innerHTML=pre.innerHTML;junto.value=pre.value||'a4';
  junto.addEventListener('change',()=>{pre.value=junto.value;pre.dispatchEvent(new Event('change'))});
  pre.addEventListener('change',()=>{junto.value=pre.value});
})();
