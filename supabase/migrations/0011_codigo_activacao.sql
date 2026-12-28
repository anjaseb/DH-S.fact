-- O número de activação passa a ser o código secreto: já não é dado a quem só sabe o NIF,
-- e é preciso para registar computadores num plano pago.
create or replace function public.estado_licenca(p_nif text) returns table (numero_activacao text, plano text, fim date)
language sql stable security definer set search_path = '' as $$
  select null::text, l.plano,
         (select max(f.fim) from public.licenca f where f.nif = l.nif and f.anulada_em is null)
  from public.licenca l
  where l.nif = upper(trim(p_nif)) and l.anulada_em is null
    and l.inicio <= current_date and l.fim > current_date
  order by l.inicio desc limit 1
$$;

alter table public.computador add column com_codigo boolean not null default false;

drop function public.activar_computador(text, text);
-- Devolve 'ok', 'limite' ou 'codigo' (falta o código ou está errado).
create function public.activar_computador(p_nif text, p_id text, p_codigo text default null) returns text
language plpgsql security definer set search_path = '' as $$
declare
  v_nif text := upper(trim(p_nif));
  v_max int;
  v_pc public.computador;
  v_valido boolean;
begin
  perform pg_advisory_xact_lock(hashtext(v_nif));
  select p.max_computadores into v_max
    from public.licenca l join public.plano p on p.codigo = l.plano
    where l.nif = v_nif and l.anulada_em is null and l.inicio <= current_date and l.fim > current_date
    order by l.inicio desc limit 1;
  -- Serve o código de qualquer plano não anulado e não terminado deste NIF (incluindo renovações).
  v_valido := exists (select 1 from public.licenca where nif = v_nif and anulada_em is null
    and fim > current_date and numero_activacao = upper(trim(coalesce(p_codigo, ''))));
  select * into v_pc from public.computador where nif = v_nif and id = p_id;

  if v_max is not null then
    -- Plano pago: só contam os computadores registados com o código.
    if v_pc.com_codigo is not true then
      if not v_valido then
        return 'codigo';
      end if;
      if (select count(*) from public.computador where nif = v_nif and com_codigo) >= v_max then
        return 'limite';
      end if;
      insert into public.computador (nif, id, com_codigo) values (v_nif, p_id, true)
        on conflict (nif, id) do update set com_codigo = true;
      return 'ok';
    end if;
    return case when (select count(*) from public.computador
      where nif = v_nif and com_codigo and registado_em < v_pc.registado_em) < v_max then 'ok' else 'limite' end;
  end if;

  -- Plano grátis: um computador, com prioridade para quem já teve o código.
  if v_pc.id is null then
    if exists (select 1 from public.computador where nif = v_nif) then
      return 'limite';
    end if;
    insert into public.computador (nif, id) values (v_nif, p_id);
    return 'ok';
  end if;
  return case when exists (select 1 from public.computador c where c.nif = v_nif and c.id <> p_id
      and (c.com_codigo > v_pc.com_codigo or (c.com_codigo = v_pc.com_codigo and c.registado_em < v_pc.registado_em)))
    then 'limite' else 'ok' end;
end $$;
revoke all on function public.activar_computador(text, text, text) from public;
grant execute on function public.activar_computador(text, text, text) to anon, authenticated;
