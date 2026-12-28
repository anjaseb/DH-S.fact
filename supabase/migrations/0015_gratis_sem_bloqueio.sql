-- O plano grátis não regista nem bloqueia computadores: saber um NIF não serve para ocupar o lugar de ninguém.
-- O Premium só se activa num computador com o código secreto.
create or replace function public.activar_computador(p_nif text, p_id text, p_codigo text default null) returns text
language plpgsql security definer set search_path = '' as $$
declare
  v_nif text := upper(trim(p_nif));
  v_codigo text := upper(trim(coalesce(p_codigo, '')));
  v_max int;
  v_pc public.computador;
begin
  perform pg_advisory_xact_lock(hashtext(v_nif));
  select p.max_computadores into v_max
    from public.licenca l join public.plano p on p.codigo = l.plano
    where l.nif = v_nif and l.anulada_em is null and l.inicio <= current_date and l.fim > current_date
    order by l.inicio desc limit 1;
  if v_max is null then
    return 'gratis';
  end if;
  select * into v_pc from public.computador where nif = v_nif and id = p_id;
  if v_pc.com_codigo then
    return case when (select count(*) from public.computador
      where nif = v_nif and com_codigo and registado_em < v_pc.registado_em) < v_max then 'ok' else 'limite' end;
  end if;
  if v_codigo = '' then
    return 'gratis';
  end if;
  if not exists (select 1 from public.licenca where nif = v_nif and anulada_em is null
      and fim > current_date and numero_activacao = v_codigo) then
    return 'codigo';
  end if;
  if (select count(*) from public.computador where nif = v_nif and com_codigo) >= v_max then
    return 'limite';
  end if;
  insert into public.computador (nif, id, com_codigo) values (v_nif, p_id, true)
    on conflict (nif, id) do update set com_codigo = true;
  return 'ok';
end $$;
-- Registos antigos sem código deixam de ter efeito.
delete from public.computador where not com_codigo;
