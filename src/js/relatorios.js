'use strict';
// Passo 10: relatórios (ecrã Relatórios) e exportação do SAF-T (ecrã Envios à AGT).
// Usa o que dados.js define: $, $$, esc, inv, msg, kzc, pct, fmtQtd, dataPT, hojeAO, abrir, ligar, aviso.
// Todo o texto vindo da base de dados é escapado antes de ser mostrado.

const MESES_LONGOS=['Janeiro','Fevereiro','Março','Abril','Maio','Junho','Julho','Agosto','Setembro','Outubro','Novembro','Dezembro'];
let REL_TIPO='iva',REL_ATUAL=null;

// ---------------------------------------------------------------- períodos
// ano e mês (0 = ano inteiro) -> datas AAAA-MM-DD
function periodoDe(ano,mes){
  ano=+ano;mes=+mes;
  if(!mes)return{inicio:ano+'-01-01',fim:ano+'-12-31'};
  const ult=new Date(Date.UTC(ano,mes,0)).getUTCDate();
  const m=String(mes).padStart(2,'0');
  return{inicio:ano+'-'+m+'-01',fim:ano+'-'+m+'-'+String(ult).padStart(2,'0')};
}
function opcoesAno(seleccionado){
  const ano=+hojeAO().slice(0,4);let o='';
  for(let a=ano;a>=ano-5;a--)o+=`<option value="${a}"${a===+seleccionado?' selected':''}>${a}</option>`;
  return o;
}
function opcoesMes(seleccionado){
  let o=`<option value="0"${+seleccionado===0?' selected':''}>Ano inteiro</option>`;
  MESES_LONGOS.forEach((n,i)=>{o+=`<option value="${i+1}"${+seleccionado===i+1?' selected':''}>${n}</option>`});
  return o;
}
function sufixoPeriodo(ano,mes){return mes?ano+'-'+String(mes).padStart(2,'0'):String(ano)}

// ---------------------------------------------------------------- formatos (ecrã e CSV)
const pad2=n=>String(n).padStart(2,'0');
const csvMoeda=c=>{const a=Math.abs(c);return (c<0?'-':'')+Math.floor(a/100)+','+pad2(a%100)};
const csvPct=bp=>{const a=Math.abs(bp);return (bp<0?'-':'')+Math.floor(a/100)+','+pad2(a%100)};
function csvQtd(m){
  const a=Math.abs(m),i=Math.floor(a/1000),f=a%1000;
  return (m<0?'-':'')+i+(f?','+String(f).padStart(3,'0').replace(/0+$/,''):'');
}
// Texto para CSV: protege contra fórmulas (=, +, -, @) e põe aspas quando preciso.
function csvTexto(v){
  let s=String(v==null?'':v);
  if(/^[=+\-@\t\r]/.test(s))s="'"+s;
  if(/[;"\n\r]/.test(s))s='"'+s.replace(/"/g,'""')+'"';
  return s;
}
// tipos: t texto, n inteiro, k dinheiro (cêntimos), q quantidade (milésimos), p taxa (pontos base)
function fmtCelula(tipo,v){
  if(v==null)return '';
  if(tipo==='k')return kzc(v);
  if(tipo==='q')return fmtQtd(v);
  if(tipo==='p')return pct(v);
  if(tipo==='n')return String(v);
  return esc(v);
}
function csvCelula(tipo,v){
  if(v==null)return '';
  if(tipo==='k')return csvMoeda(v);
  if(tipo==='q')return csvQtd(v);
  if(tipo==='p')return csvPct(v);
  if(tipo==='n')return String(v);
  return csvTexto(v);
}
function csvDe(r){
  const l=[r.cab.map(csvTexto).join(';')];
  r.linhas.forEach(x=>l.push(x.map((v,i)=>csvCelula(r.tipos[i],v)).join(';')));
  if(r.total)l.push(r.total.map((v,i)=>csvCelula(r.tipos[i],v)).join(';'));
  return l.join('\r\n')+'\r\n';
}
const soma=(a,f)=>a.reduce((t,x)=>t+f(x),0);

// ---------------------------------------------------------------- construção de cada relatório
// Cada função recebe o que o Rust devolveu e devolve {titulo,nota,cab,tipos,linhas,total}.
function relIva(d){
  return{
    titulo:'Resumo do IVA',
    nota:'Incidência e IVA por taxa, a partir dos valores gravados em cada documento. Notas de crédito a negativo.',
    cab:['Código','Taxa','Isenção','Linhas','Incidência','IVA'],
    tipos:['t','p','t','n','k','k'],
    linhas:d.map(x=>[x.codigo_iva,x.taxa_iva_bp,x.codigo_isencao?x.codigo_isencao+(x.motivo_isencao?' · '+x.motivo_isencao:''):'',x.linhas,x.incidencia_cent,x.iva_cent]),
    total:d.length?['Total',null,'',soma(d,x=>x.linhas),soma(d,x=>x.incidencia_cent),soma(d,x=>x.iva_cent)]:null
  };
}
function relClientes(d){
  return{
    titulo:'Vendas por cliente',
    nota:'Vendas líquidas de notas de crédito, agrupadas pelo NIF. Mostra documentos emitidos, não dinheiro recebido.',
    cab:['NIF','Cliente','Documentos','Sem IVA','IVA','Total'],
    tipos:['t','t','n','k','k','k'],
    linhas:d.map(x=>[x.nif,x.nome,x.documentos,x.liquido_cent,x.iva_cent,x.total_cent]),
    total:d.length?['Total','',soma(d,x=>x.documentos),soma(d,x=>x.liquido_cent),soma(d,x=>x.iva_cent),soma(d,x=>x.total_cent)]:null
  };
}
function relArtigos(d){
  return{
    titulo:'Vendas por artigo',
    nota:'Quantidades e vendas líquidas de notas de crédito.',
    cab:['Código','Artigo','Quantidade','Sem IVA','IVA','Total'],
    tipos:['t','t','q','k','k','k'],
    linhas:d.map(x=>[x.codigo,x.descricao,x.quantidade_milesimos,x.liquido_cent,x.iva_cent,x.liquido_cent+x.iva_cent]),
    total:d.length?['Total','',null,soma(d,x=>x.liquido_cent),soma(d,x=>x.iva_cent),soma(d,x=>x.liquido_cent+x.iva_cent)]:null
  };
}
function relReceber(d){
  return{
    titulo:'Por receber',
    nota:'Situação a '+dataPT(d.data)+'. Até 30 dias: '+kzc(d.ate_30_cent)+' · 31 a 60: '+kzc(d.de_31_a_60_cent)+' · 61 a 90: '+kzc(d.de_61_a_90_cent)+' · mais de 90: '+kzc(d.mais_de_90_cent)+'. A idade conta-se desde a data do documento: o DH s.fact ainda não guarda datas de vencimento.',
    cab:['Documento','Cliente','Data','Dias','Total','Pago','Em aberto'],
    tipos:['t','t','t','n','k','k','k'],
    linhas:d.linhas.map(x=>[x.documento_no,x.cliente_nome,dataPT(x.data_documento),x.dias,x.total_cent,x.pago_cent,x.em_aberto_cent]),
    total:d.linhas.length?['Total','','',null,soma(d.linhas,x=>x.total_cent),soma(d.linhas,x=>x.pago_cent),d.total_cent]:null
  };
}
function relRecebimentos(d){
  const linhas=d.formas.map(x=>[x.forma,x.recibos,x.total_cent]);
  if(d.facturas_recibo)linhas.push(['Facturas-recibo (sem forma de pagamento registada)',d.facturas_recibo,d.facturas_recibo_cent]);
  return{
    titulo:'Recebimentos',
    nota:'Dinheiro recebido no período: recibos por forma de pagamento e facturas-recibo (líquidas de notas de crédito).',
    cab:['Forma de pagamento','Documentos','Valor'],
    tipos:['t','n','k'],
    linhas,
    total:linhas.length?['Total',soma(linhas,x=>x[1]),d.total_cent]:null
  };
}

// ---------------------------------------------------------------- ecrã
function periodoRel(){return periodoDe($('#rel-ano').value,$('#rel-mes').value)}
function desenharRel(r){
  REL_ATUAL=r;
  $('#rel-titulo').textContent=r.titulo;$('#rel-nota').textContent=r.nota;
  const dir=i=>r.tipos[i]==='t'?'':' class="r"';
  $('#rel-cab').innerHTML='<tr>'+r.cab.map((c,i)=>`<th${dir(i)}>${esc(c)}</th>`).join('')+'</tr>';
  const linha=(x,forte)=>'<tr>'+x.map((v,i)=>{const t=fmtCelula(r.tipos[i],v);return `<td${dir(i)}>${forte&&t?'<b>'+t+'</b>':t}</td>`}).join('')+'</tr>';
  $('#rel-corpo').innerHTML=r.linhas.map(x=>linha(x,false)).join('')+(r.total?linha(r.total,true):'');
  $('#rel-vazio').hidden=r.linhas.length>0;
  $('#rel-csv').disabled=$('#rel-xlsx').disabled=r.linhas.length===0;
}
async function carregarRelatorios(){
  if(!$('#rel-ano').options.length){
    $('#rel-ano').innerHTML=opcoesAno(hojeAO().slice(0,4));
    $('#rel-mes').innerHTML=opcoesMes(+hojeAO().slice(5,7));
  }
  const er=$('#rel-err');er.hidden=true;
  $('#rel-periodo').hidden=REL_TIPO==='receber';
  $$('#rel-tipo .chip').forEach(c=>c.classList.toggle('on',c.dataset.r===REL_TIPO));
  const p=periodoRel(),a={inicio:p.inicio,fim:p.fim};
  try{
    if(REL_TIPO==='iva')desenharRel(relIva(await inv('relatorio_iva',a)));
    else if(REL_TIPO==='clientes')desenharRel(relClientes(await inv('relatorio_clientes',a)));
    else if(REL_TIPO==='artigos')desenharRel(relArtigos(await inv('relatorio_artigos',a)));
    else if(REL_TIPO==='receber')desenharRel(relReceber(await inv('relatorio_por_receber')));
    else desenharRel(relRecebimentos(await inv('relatorio_recebimentos',a)));
  }catch(x){
    REL_ATUAL=null;
    $('#rel-corpo').innerHTML='';$('#rel-cab').innerHTML='';$('#rel-vazio').hidden=true;$('#rel-csv').disabled=$('#rel-xlsx').disabled=true;
    er.textContent=msg(x);er.hidden=false;
  }
}
$('#rel-tipo').addEventListener('click',e=>{const c=e.target.closest('.chip');if(c){REL_TIPO=c.dataset.r;carregarRelatorios()}});
$('#rel-ano').addEventListener('change',carregarRelatorios);
$('#rel-mes').addEventListener('change',carregarRelatorios);

$('#rel-csv').addEventListener('click',async()=>{
  if(!REL_ATUAL)return;
  const er=$('#rel-err');er.hidden=true;
  const nome=REL_TIPO==='receber'?'dh-sfact-por-receber-'+hojeAO()+'.csv'
    :'dh-sfact-'+{iva:'iva',clientes:'vendas-clientes',artigos:'vendas-artigos',recebimentos:'recebimentos'}[REL_TIPO]+'-'+sufixoPeriodo($('#rel-ano').value,+$('#rel-mes').value)+'.csv';
  try{
    const destino=await inv('escolher_destino_ficheiro',{nome,extensao:'csv'});
    if(!destino)return;
    await inv('gravar_csv',{destino,conteudo:csvDe(REL_ATUAL)});
    aviso('Ficheiro guardado em '+destino);
  }catch(x){er.textContent=msg(x);er.hidden=false}
});

// ---------------------------------------------------------------- SAF-T
$('#agt-saft').addEventListener('click',()=>{
  const ano=hojeAO().slice(0,4),mes=+hojeAO().slice(5,7);
  const f=$('#f-saft');
  f.elements.ano.innerHTML=opcoesAno(ano);f.elements.mes.innerHTML=opcoesMes(mes);
  abrir('#d-saft');
});
ligar('#f-saft',async(d,f)=>{
  const p=periodoDe(d.ano,d.mes);
  let nif='';try{nif=(await inv('obter_empresa')).nif||''}catch(x){}
  const nome='SAFT-AO_'+(nif?nif+'_':'')+sufixoPeriodo(d.ano,+d.mes)+'.xml';
  const destino=await inv('escolher_destino_ficheiro',{nome,extensao:'xml'});
  if(!destino)return; // cancelou a escolha do local: a janela fica aberta
  const r=await inv('exportar_saft',{inicio:p.inicio,fim:p.fim,destino});
  f.closest('dialog').close();
  const ok=$('#saft-ok');
  ok.textContent='SAF-T guardado em '+r.caminho+': '+r.documentos+(r.documentos===1?' documento':' documentos')+' e '+r.recibos+(r.recibos===1?' recibo.':' recibos.');
  ok.hidden=false;
  $('#saft-avisos').innerHTML=r.avisos.map(a=>`<li><p>${esc(a)}</p></li>`).join('');
});
