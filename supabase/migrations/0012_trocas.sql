-- Troca de computadores pelo próprio cliente, com o código, até 2 por ano.
alter table public.computador add column visto_em timestamptz not null default now();

create table public.troca (nif text not null, feita_em timestamptz not null default now());
alter table public.troca enable row level security;
revoke all on public.troca from anon, authenticated;

create function public.substituir_computador(p_nif text, p_id text, p_codigo text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_nif text := upper(trim(p_nif));
  v_velho text;
begin
  perform pg_advisory_xact_lock(hashtext(v_nif));
  if not exists (select 1 from public.licenca where nif = v_nif and anulada_em is null
      and fim > current_date and numero_activacao = upper(trim(coalesce(p_codigo, '')))) then
    raise exception 'Código de activação errado.';
  end if;
  if (select count(*) from public.troca where nif = v_nif and feita_em > now() - interval '1 year') >= 2 then
    raise exception 'Já fez 2 trocas este ano. Contacte o produtor.';
  end if;
  select id into v_velho from public.computador where nif = v_nif and com_codigo and id <> p_id
    order by visto_em, registado_em limit 1;
  if v_velho is null then
    raise exception 'Não há outro computador para substituir.';
  end if;
  delete from public.computador where nif = v_nif and id = v_velho;
  insert into public.troca (nif) values (v_nif);
end $$;
revoke all on function public.substituir_computador(text, text, text) from public;
grant execute on function public.substituir_computador(text, text, text) to anon, authenticated;
