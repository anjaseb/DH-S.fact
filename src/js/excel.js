// Passo 7 (parte): relatórios em .xlsx, sem bibliotecas (um zip sem compressão com XML).
function crc32(b){let c=-1;for(const x of b){c^=x;for(let i=0;i<8;i++)c=c>>>1^(c&1?0xEDB88320:0)}return (c^-1)>>>0}
function zipar(ficheiros){
  const enc=new TextEncoder(),saida=[],indice=[];let pos=0,tam=0;
  const n=(v,b)=>Array.from({length:b},(_,i)=>v>>>8*i&255);
  for(const [nome,texto] of ficheiros){
    const d=enc.encode(texto),nm=enc.encode(nome);
    const comum=[...n(20,2),...n(0x800,2),...n(0,2),...n(0,2),...n(33,2),...n(crc32(d),4),...n(d.length,4),...n(d.length,4),...n(nm.length,2),...n(0,2)];
    const local=[...n(0x04034b50,4),...comum,...nm];
    const central=[...n(0x02014b50,4),...n(20,2),...comum,...n(0,2),...n(0,2),...n(0,2),...n(0,4),...n(pos,4),...nm];
    saida.push(local,d);indice.push(central);pos+=local.length+d.length;tam+=central.length;
  }
  const fim=[...n(0x06054b50,4),...n(0,4),...n(indice.length,2),...n(indice.length,2),...n(tam,4),...n(pos,4),...n(0,2)];
  const r=[];for(const parte of [...saida,...indice,fim])for(const x of parte)r.push(x);
  return r;
}
function xlsxDe(r){
  const x=v=>String(v).replace(/[\x00-\x08\x0B\x0C\x0E-\x1F]/g,'').replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;');
  const texto=(v,s=0)=>`<c t="inlineStr" s="${s}"><is><t>${x(v)}</t></is></c>`;
  // Estilos: 0 geral, 1 dinheiro, 2 percentagem, 3 negrito, 4 dinheiro a negrito
  const celula=(tipo,v,forte)=>{
    if(v==null||v==='')return '<c/>';
    if(tipo==='k')return `<c s="${forte?4:1}"><v>${v/100}</v></c>`;
    if(tipo==='p')return `<c s="2"><v>${v/10000}</v></c>`;
    if(tipo==='q')return `<c><v>${v/1000}</v></c>`;
    if(tipo==='n')return `<c s="${forte?3:0}"><v>${Number(v)}</v></c>`;
    return texto(v,forte?3:0);
  };
  const linha=(l,forte)=>'<row>'+l.map((v,i)=>celula(r.tipos[i],v,forte)).join('')+'</row>';
  const folha='<row>'+r.cab.map(c=>texto(c,3)).join('')+'</row>'+r.linhas.map(l=>linha(l,false)).join('')+(r.total?linha(r.total,true):'');
  const X='<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',M='http://schemas.openxmlformats.org/spreadsheetml/2006/main',R='http://schemas.openxmlformats.org/officeDocument/2006/relationships',P='http://schemas.openxmlformats.org/package/2006/relationships',T='application/vnd.openxmlformats-officedocument.spreadsheetml.';
  const xf=(num,fonte)=>`<xf numFmtId="${num}" fontId="${fonte}" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyFont="1"/>`;
  return zipar([
    ['[Content_Types].xml',`${X}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="${T}sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="${T}worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="${T}styles+xml"/></Types>`],
    ['_rels/.rels',`${X}<Relationships xmlns="${P}"><Relationship Id="rId1" Type="${R}/officeDocument" Target="xl/workbook.xml"/></Relationships>`],
    ['xl/workbook.xml',`${X}<workbook xmlns="${M}" xmlns:r="${R}"><sheets><sheet name="Relatório" sheetId="1" r:id="rId1"/></sheets></workbook>`],
    ['xl/_rels/workbook.xml.rels',`${X}<Relationships xmlns="${P}"><Relationship Id="rId1" Type="${R}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="${R}/styles" Target="styles.xml"/></Relationships>`],
    ['xl/styles.xml',`${X}<styleSheet xmlns="${M}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="5">${xf(0,0)}${xf(4,0)}${xf(10,0)}${xf(0,1)}${xf(4,1)}</cellXfs></styleSheet>`],
    ['xl/worksheets/sheet1.xml',`${X}<worksheet xmlns="${M}"><cols><col min="1" max="${r.cab.length}" width="20" customWidth="1"/></cols><sheetData>${folha}</sheetData></worksheet>`]
  ]);
}
if(typeof document!=='undefined')$('#rel-xlsx').addEventListener('click',async()=>{
  if(!REL_ATUAL)return;
  const er=$('#rel-err');er.hidden=true;
  if(!await temPlanoPago()){
    er.textContent='Exportar para Excel faz parte do plano pago (menu Planos, só o administrador). Se já pagou, ligue-se à internet e tente de novo.';
    er.hidden=false;return;
  }
  const nome='dhsf-'+REL_TIPO+'-'+(REL_TIPO==='receber'?hojeAO():sufixoPeriodo($('#rel-ano').value,+$('#rel-mes').value))+'.xlsx';
  try{
    const destino=await inv('escolher_destino_ficheiro',{nome,extensao:'xlsx'});
    if(!destino)return;
    await inv('gravar_xlsx',{destino,conteudo:xlsxDe(REL_ATUAL)});
    aviso('Ficheiro guardado em '+destino);
  }catch(x){er.textContent=msg(x);er.hidden=false}
});
