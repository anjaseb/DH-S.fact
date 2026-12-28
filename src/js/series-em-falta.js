'use strict';
// Tipos sem série activa, por estabelecimento. Em Dezembro olha também para o ano seguinte.
function seriesEmFalta(estabelecimentos,series,hoje){
  const ano=+hoje.slice(0,4),anos=hoje.slice(5,7)==='12'?[ano,ano+1]:[ano],falta=[];
  for(const e of estabelecimentos.filter(e=>e.activo!==false))for(const a of anos){
    const tipos=['FT','FR','FA','NC','RG'].filter(t=>!series.some(s=>s.activa&&s.ano===a&&s.estabelecimento_id===e.id&&s.tipo_documento===t));
    if(tipos.length)falta.push({estabelecimento:e.nome,ano:a,tipos});
  }
  return falta;
}
if(typeof module!=='undefined')module.exports={seriesEmFalta};
