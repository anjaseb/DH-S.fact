-- Passo 3: planos, pedidos (NIF + referência da transferência) e licenças.

create table public.plano (
  codigo text primary key,
  nome text not null,
  meses int not null check (meses > 0),
  preco_cent bigint check (preco_cent > 0) -- por definir
);
insert into public.plano (codigo, nome, meses) values
  ('semestral', 'Plano de 6 meses', 6),
  ('anual', 'Plano anual', 12);

-- Quem pode ver pedidos e conceder planos (o produtor do programa).
create table public.produtor (
  user_id uuid primary key references auth.users(id) on delete cascade
);

create table public.pedido (
  id uuid primary key default gen_random_uuid(),
  nif text not null check (nif ~ '^[0-9A-Z]{9,14}$'),
  plano text not null references public.plano(codigo),
  referencia text not null check (length(referencia) between 4 and 60),
  estado text not null default 'pendente' check (estado in ('pendente', 'concedido')),
  criado_em timestamptz not null default now(),
  unique (nif, referencia)
);

create table public.licenca (
  numero_activacao text primary key,
  pedido_id uuid not null unique references public.pedido(id),
  nif text not null,
  plano text not null references public.plano(codigo),
  inicio date not null,
  fim date not null
);
create index on public.licenca (nif, fim desc);

alter table public.plano enable row level security;
alter table public.produtor enable row level security;
alter table public.pedido enable row level security;
alter table public.licenca enable row level security;
revoke all on public.plano, public.produtor, public.pedido, public.licenca from anon, authenticated;
grant select on public.plano to anon, authenticated;
grant select on public.produtor, public.pedido, public.licenca to authenticated;

create policy ler on public.plano for select to anon, authenticated using (true);
create policy ler on public.produtor for select to authenticated
  using (user_id = (select auth.uid()));
create policy ler on public.pedido for select to authenticated
  using (exists (select 1 from public.produtor where user_id = (select auth.uid())));
create policy ler on public.licenca for select to authenticated
  using (exists (select 1 from public.produtor where user_id = (select auth.uid())));

-- O cliente envia o NIF, o plano e a referência. Não activa nada.
create function public.enviar_pedido(p_nif text, p_plano text, p_referencia text) returns void
language plpgsql security definer set search_path = '' as $$
begin
  insert into public.pedido (nif, plano, referencia)
  values (upper(trim(p_nif)), p_plano, upper(trim(p_referencia)))
  on conflict (nif, referencia) do nothing;
end $$;
revoke all on function public.enviar_pedido(text, text, text) from public;
grant execute on function public.enviar_pedido(text, text, text) to anon, authenticated;

-- O produtor confirma o pagamento no banco e concede o plano. Devolve o número de activação.
create function public.conceder_plano(p_pedido uuid) returns text
language plpgsql security definer set search_path = '' as $$
declare
  v public.pedido;
  v_meses int;
  v_inicio date;
  v_numero text;
begin
  if not exists (select 1 from public.produtor where user_id = auth.uid()) then
    raise exception 'Sem permissão.' using errcode = '42501';
  end if;
  select * into v from public.pedido where id = p_pedido and estado = 'pendente' for update;
  if not found then
    raise exception 'Pedido inexistente ou já concedido.';
  end if;
  select meses into v_meses from public.plano where codigo = v.plano;
  -- Uma renovação antecipada começa quando acaba o plano em curso.
  select greatest(current_date, coalesce(max(fim), current_date)) into v_inicio
    from public.licenca where nif = v.nif;
  v_numero := upper(substr(replace(gen_random_uuid()::text, '-', ''), 1, 12));
  insert into public.licenca values
    (v_numero, v.id, v.nif, v.plano, v_inicio, (v_inicio + make_interval(months => v_meses))::date);
  update public.pedido set estado = 'concedido' where id = v.id;
  return v_numero;
end $$;
revoke all on function public.conceder_plano(uuid) from public, anon;
grant execute on function public.conceder_plano(uuid) to authenticated;
