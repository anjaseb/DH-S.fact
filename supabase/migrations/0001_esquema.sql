-- Passo 10.1: cópia online, só de leitura, dos dados do DH s.fact.
-- Não guarda senhas, chaves, assinaturas (JWS) nem preços de custo. Valores em cêntimos.
create table public.empresa (
  id uuid primary key default gen_random_uuid(),
  nome text not null,
  nif text not null unique,
  actualizado_em timestamptz -- última sincronização
);
-- Quem pode ver cada empresa.
create table public.membro (
  user_id uuid not null references auth.users(id) on delete cascade,
  empresa_id uuid not null references public.empresa(id) on delete cascade,
  primary key (user_id, empresa_id)
);
create table public.documento (
  empresa_id uuid not null references public.empresa(id) on delete cascade,
  documento_no text not null,
  tipo text not null check (tipo in ('FT','FR','FA','NC')),
  estabelecimento text not null,
  data_documento date not null,
  cliente_nome text not null,
  cliente_nif text not null,
  total_sem_iva_cent bigint not null,
  total_iva_cent bigint not null,
  total_cent bigint not null,
  em_aberto_cent bigint not null default 0,
  referencia_no text, -- nas notas de crédito, a factura de origem
  primary key (empresa_id, documento_no)
);
create index on public.documento (empresa_id, data_documento desc);
create table public.recibo (
  empresa_id uuid not null references public.empresa(id) on delete cascade,
  documento_no text not null,
  data_documento date not null,
  cliente_nome text not null,
  total_cent bigint not null,
  forma_pagamento text not null,
  primary key (empresa_id, documento_no)
);
create table public.artigo (
  empresa_id uuid not null references public.empresa(id) on delete cascade,
  codigo text not null,
  descricao text not null,
  tipo text not null check (tipo in ('produto','servico')),
  preco_cent bigint not null,
  stock_milesimos bigint not null default 0,
  stock_minimo_milesimos bigint not null default 0,
  activo boolean not null default true,
  primary key (empresa_id, codigo)
);

-- Segurança: cada utilizador só lê as suas empresas e não escreve nada.
alter table public.empresa enable row level security;
alter table public.membro enable row level security;
alter table public.documento enable row level security;
alter table public.recibo enable row level security;
alter table public.artigo enable row level security;

revoke all on public.empresa, public.membro, public.documento, public.recibo, public.artigo from anon, authenticated;
grant select on public.empresa, public.membro, public.documento, public.recibo, public.artigo to authenticated;

create policy ler on public.membro for select to authenticated
  using (user_id = (select auth.uid()));
create policy ler on public.empresa for select to authenticated
  using (id in (select empresa_id from public.membro where user_id = (select auth.uid())));
create policy ler on public.documento for select to authenticated
  using (empresa_id in (select empresa_id from public.membro where user_id = (select auth.uid())));
create policy ler on public.recibo for select to authenticated
  using (empresa_id in (select empresa_id from public.membro where user_id = (select auth.uid())));
create policy ler on public.artigo for select to authenticated
  using (empresa_id in (select empresa_id from public.membro where user_id = (select auth.uid())));
