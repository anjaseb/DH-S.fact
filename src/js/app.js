const $=s=>document.querySelector(s),kz=n=>n.toLocaleString('pt-PT')+' Kz';
const B=(t,c)=>`<span class="b ${c}">${t}</span>`;
const A={Validado:'ok',Pendente:'wn',Rejeitado:'bd'},P={Pago:'ok','Por pagar':'wn',Parcial:'wn'};
const rows=(id,a)=>$(id).innerHTML=a.map(r=>'<tr>'+r.map(c=>`<td${/Kz$/.test(c)?' class=r':''}>${c}</td>`).join('')+'</tr>').join('');
const docs=[['FT 2026/0142','Hotel Atlântico do Namibe','30/11/2026',385000,'Por pagar','Pendente'],['FR 2026/0141','Escola Horizonte, Lda.','29/11/2026',210000,'Pago','Validado'],['FT 2026/0140','Mercado Central Armazéns','28/11/2026',1120000,'Parcial','Validado'],['NC 2026/0007','Mercado Central Armazéns','27/11/2026',-45000,'Pago','Validado'],['FT 2026/0139','Clínica Savana','27/11/2026',540000,'Por pagar','Rejeitado']];
rows('#t-rec',docs.map(d=>[d[0],d[1],kz(d[3]),B(d[5],A[d[5]])]));
const q=[['FT 2026/0139','O NIF do cliente é inválido. Corrija o NIF e reenvie.',B('Rejeitado','bd')],['FT 2026/0142','Aguarda ligação. Será enviado automaticamente.',B('Pendente','wn')],['FR 2026/0143','Emitido sem ligação. Será enviado automaticamente.',B('Pendente','wn')]];
const ql=q.map(x=>`<li><span><strong>${x[0]}</strong> ${x[2]}</span><p>${x[1]}</p></li>`).join('');
$('#q-dash').innerHTML=$('#q-agt').innerHTML=ql;
const m=[['Jul',3.1],['Ago',3.8],['Set',4.2],['Out',3.9],['Nov',4.8],['Dez',2.1]];
$('#bars').innerHTML=m.map(x=>`<div>${x[1]}M<span></span>${x[0]}</div>`).join('');document.querySelectorAll('#bars span').forEach((e,i)=>e.style.height=m[i][1]*17+'%');
$('#hoje').textContent=new Date().toLocaleDateString('pt-PT',{day:'numeric',month:'long',year:'numeric'});
function show(){let h=(location.hash||'#painel').slice(1);const l=document.querySelector('nav a[href="#'+h+'"]');if(l&&l.hidden)h='painel';document.querySelectorAll('.view').forEach(v=>v.hidden=v.id!==h);document.querySelectorAll('nav a').forEach(a=>a.classList.toggle('on',a.hash==='#'+h))}
addEventListener('hashchange',show);show();
$('#sync').onclick=e=>{const b=e.currentTarget,o=b.classList.toggle('off');b.lastChild.textContent=o?'Modo offline · 3 em fila':'Ligado à AGT'};
const root=document.documentElement;let tema=null;try{tema=localStorage.getItem('tema')}catch(e){}
root.dataset.theme=tema||(matchMedia('(prefers-color-scheme:dark)').matches?'dark':'light');
$('#theme').onclick=()=>{const t=root.dataset.theme==='dark'?'light':'dark';root.dataset.theme=t;try{localStorage.setItem('tema',t)}catch(e){}};
document.querySelectorAll('.chip').forEach(c=>c.addEventListener('click',()=>{c.parentElement.querySelectorAll('.chip').forEach(x=>x.classList.remove('on'));c.classList.add('on')}));
