-- Limite de computadores por plano: grátis 1, 6 meses 6, anual 10.
alter table public.plano add column max_computadores int not null default 1 check (max_computadores > 0);
update public.plano set max_computadores = 6, nome = 'Plano de 6 meses (até 6 computadores)' where codigo = 'semestral';
update public.plano set max_computadores = 10, nome = 'Plano anual (até 10 computadores)' where codigo = 'anual';

create table public.computador (
  nif text not null check (nif ~ '^[0-9A-Z]{9,14}$'),
  id text not null check (length(id) between 16 and 64),
  registado_em timestamptz not null default clock_timestamp(),
  primary key (nif, id)
);
alter table public.computador enable row level security;
revoke all on public.computador from anon, authenticated;

-- Regista o computador se couber e diz se pode emitir. Os primeiros registados têm prioridade,
-- para o limite também valer quando um plano acaba.
create function public.activar_computador(p_nif text, p_id text) returns boolean
language plpgsql security definer set search_path = '' as $$
declare
  v_nif text := upper(trim(p_nif));
  v_max int;
  v_desde timestamptz;
begin
  perform pg_advisory_xact_lock(hashtext(v_nif));
  select p.max_computadores into v_max
    from public.licenca l join public.plano p on p.codigo = l.plano
    where l.nif = v_nif and l.anulada_em is null and l.inicio <= current_date and l.fim > current_date
    order by l.inicio desc limit 1;
  v_max := coalesce(v_max, 1);
  select registado_em into v_desde from public.computador where nif = v_nif and id = p_id;
  if v_desde is null then
    if (select count(*) from public.computador where nif = v_nif) >= v_max then
      return false;
    end if;
    insert into public.computador (nif, id) values (v_nif, p_id);
    return true;
  end if;
  return (select count(*) from public.computador where nif = v_nif and registado_em < v_desde) < v_max;
end $$;
revoke all on function public.activar_computador(text, text) from public;
grant execute on function public.activar_computador(text, text) to anon, authenticated;

create function public.libertar_computadores(p_nif text) returns int
language plpgsql security definer set search_path = '' as $$
declare
  v_n int;
begin
  if not exists (select 1 from public.produtor where user_id = auth.uid()) then
    raise exception 'Sem permissão.' using errcode = '42501';
  end if;
  delete from public.computador where nif = upper(trim(p_nif));
  get diagnostics v_n = row_count;
  return v_n;
end $$;
revoke all on function public.libertar_computadores(text) from public, anon;
grant execute on function public.libertar_computadores(text) to authenticated;
