'use strict';
// Total por extenso (art. 10.º, n.º 1, alínea d, do DP 71/25). Recebe cêntimos; até 999 999 999 999,99 Kz.
function numeroExtenso(n){
  const U=['zero','um','dois','três','quatro','cinco','seis','sete','oito','nove','dez','onze','doze','treze','catorze','quinze','dezasseis','dezassete','dezoito','dezanove'];
  const D=['','','vinte','trinta','quarenta','cinquenta','sessenta','setenta','oitenta','noventa'];
  const C=['','cento','duzentos','trezentos','quatrocentos','quinhentos','seiscentos','setecentos','oitocentos','novecentos'];
  // «e» antes do resto quando este é um só grupo abaixo de cem ou de centenas certas.
  const liga=r=>{const g=r<1000?r:r%1000===0?r/1000:null;return g!==null&&(g<100||g%100===0)?' e ':' '};
  if(n<20)return U[n];
  if(n<100)return D[Math.floor(n/10)]+(n%10?' e '+U[n%10]:'');
  if(n===100)return 'cem';
  if(n<1000)return C[Math.floor(n/100)]+(n%100?' e '+numeroExtenso(n%100):'');
  const base=n<1e6?1000:1e6,q=Math.floor(n/base),r=n%base;
  const cabeca=base===1000?(q===1?'mil':numeroExtenso(q)+' mil'):(q===1?'um milhão':numeroExtenso(q)+' milhões');
  return cabeca+(r?liga(r)+numeroExtenso(r):'');
}
function extensoKz(cent){
  const v=Math.abs(cent),k=Math.floor(v/100),c=v%100,p=[];
  if(k)p.push(numeroExtenso(k)+(k>=1e6&&k%1e6===0?' de':'')+(k===1?' kwanza':' kwanzas'));
  if(c)p.push(numeroExtenso(c)+(c===1?' cêntimo':' cêntimos'));
  return p.join(' e ')||'zero kwanzas';
}
if(typeof module!=='undefined')module.exports={extensoKz};
