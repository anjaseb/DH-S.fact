-- Anular um plano concedido por engano. A linha fica guardada, com o motivo.
alter table public.licenca add column anulada_em timestamptz, add column motivo_anulacao text;
alter table public.pedido drop constraint pedido_estado_check;
alter table public.pedido add constraint pedido_estado_check
  check (estado in ('pendente', 'concedido', 'anulado'));

create function public.anular_plano(p_numero text, p_motivo text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_pedido uuid;
begin
  if not exists (select 1 from public.produtor where user_id = auth.uid()) then
    raise exception 'Sem permissão.' using errcode = '42501';
  end if;
  if length(trim(coalesce(p_motivo, ''))) < 3 then
    raise exception 'Indique o motivo.';
  end if;
  update public.licenca set anulada_em = now(), motivo_anulacao = left(trim(p_motivo), 200)
    where numero_activacao = p_numero and anulada_em is null
    returning pedido_id into v_pedido;
  if v_pedido is null then
    raise exception 'Plano inexistente ou já anulado.';
  end if;
  update public.pedido set estado = 'anulado' where id = v_pedido;
end $$;
revoke all on function public.anular_plano(text, text) from public, anon;
grant execute on function public.anular_plano(text, text) to authenticated;

-- Os planos anulados deixam de contar.
create or replace function public.estado_licenca(p_nif text) returns table (numero_activacao text, plano text, fim date)
language sql stable security definer set search_path = '' as $$
  select l.numero_activacao, l.plano,
         (select max(f.fim) from public.licenca f where f.nif = l.nif and f.anulada_em is null)
  from public.licenca l
  where l.nif = upper(trim(p_nif)) and l.anulada_em is null
    and l.inicio <= current_date and l.fim > current_date
  order by l.inicio desc limit 1
$$;

create or replace function public.empresa_paga(p_empresa uuid) returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (select 1 from public.empresa e join public.licenca l on l.nif = upper(trim(e.nif))
   where e.id = p_empresa and l.anulada_em is null
     and l.inicio <= current_date and l.fim > current_date)
$$;

create or replace function public.conceder_plano(p_pedido uuid) returns text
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
  select greatest(current_date, coalesce(max(fim), current_date)) into v_inicio
    from public.licenca where nif = v.nif and anulada_em is null;
  v_numero := upper(substr(replace(gen_random_uuid()::text, '-', ''), 1, 12));
  insert into public.licenca (numero_activacao, pedido_id, nif, plano, inicio, fim)
  values (v_numero, v.id, v.nif, v.plano, v_inicio, (v_inicio + make_interval(months => v_meses))::date);
  update public.pedido set estado = 'concedido' where id = v.id;
  return v_numero;
end $$;
