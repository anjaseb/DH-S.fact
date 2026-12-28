-- Correcções aos planos (correr depois de 0013).

-- 1. Quem pagou e ainda não escreveu o código não pode ficar sem facturar:
--    o primeiro computador continua a funcionar como no plano grátis.
create or replace function public.activar_computador(p_nif text, p_id text, p_codigo text default null) returns text
language plpgsql security definer set search_path = '' as $$
declare
  v_nif text := upper(trim(p_nif));
  v_codigo text := upper(trim(coalesce(p_codigo, '')));
  v_max int;
  v_pc public.computador;
  v_valido boolean;
begin
  perform pg_advisory_xact_lock(hashtext(v_nif));
  select p.max_computadores into v_max
    from public.licenca l join public.plano p on p.codigo = l.plano
    where l.nif = v_nif and l.anulada_em is null and l.inicio <= current_date and l.fim > current_date
    order by l.inicio desc limit 1;
  v_valido := exists (select 1 from public.licenca where nif = v_nif and anulada_em is null
    and fim > current_date and numero_activacao = v_codigo);
  select * into v_pc from public.computador where nif = v_nif and id = p_id;

  if v_max is not null then
    if v_pc.com_codigo then
      return case when (select count(*) from public.computador
        where nif = v_nif and com_codigo and registado_em < v_pc.registado_em) < v_max then 'ok' else 'limite' end;
    end if;
    if v_valido then
      if (select count(*) from public.computador where nif = v_nif and com_codigo) >= v_max then
        return 'limite';
      end if;
      insert into public.computador (nif, id, com_codigo) values (v_nif, p_id, true)
        on conflict (nif, id) do update set com_codigo = true;
      return 'ok';
    end if;
    -- Código escrito mas errado.
    if v_codigo <> '' then
      return 'codigo';
    end if;
  end if;

  -- Regra do plano grátis: um computador, com prioridade para quem já teve o código.
  if v_pc.id is null then
    if exists (select 1 from public.computador where nif = v_nif) then
      return case when v_max is null then 'limite' else 'codigo' end;
    end if;
    insert into public.computador (nif, id) values (v_nif, p_id);
    return 'ok';
  end if;
  if exists (select 1 from public.computador c where c.nif = v_nif and c.id <> p_id
      and (c.com_codigo > v_pc.com_codigo or (c.com_codigo = v_pc.com_codigo and c.registado_em < v_pc.registado_em))) then
    return case when v_max is null then 'limite' else 'codigo' end;
  end if;
  return 'ok';
end $$;

-- 2. Anular um plano não pode deixar a renovação seguinte à espera: os planos por começar são antecipados.
create or replace function public.anular_plano(p_numero text, p_motivo text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_pedido uuid;
  v_nif text;
  v_fim date;
  r record;
begin
  if not exists (select 1 from public.produtor where user_id = auth.uid()) then
    raise exception 'Sem permissão.' using errcode = '42501';
  end if;
  if length(trim(coalesce(p_motivo, ''))) < 3 then
    raise exception 'Indique o motivo.';
  end if;
  update public.licenca set anulada_em = now(), motivo_anulacao = left(trim(p_motivo), 200)
    where numero_activacao = p_numero and anulada_em is null
    returning pedido_id, nif into v_pedido, v_nif;
  if v_pedido is null then
    raise exception 'Plano inexistente ou já anulado.';
  end if;
  update public.pedido set estado = 'anulado' where id = v_pedido;

  select greatest(current_date, coalesce(max(fim), current_date)) into v_fim
    from public.licenca where nif = v_nif and anulada_em is null and inicio <= current_date;
  for r in select l.numero_activacao, p.meses from public.licenca l join public.plano p on p.codigo = l.plano
      where l.nif = v_nif and l.anulada_em is null and l.inicio > current_date order by l.inicio loop
    update public.licenca set inicio = v_fim, fim = (v_fim + make_interval(months => r.meses))::date
      where numero_activacao = r.numero_activacao
      returning fim into v_fim;
  end loop;
end $$;
