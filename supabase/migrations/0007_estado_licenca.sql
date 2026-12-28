-- Passo 6: o programa consulta, pelo NIF, o plano em vigor.
create function public.estado_licenca(p_nif text) returns table (numero_activacao text, plano text, fim date)
language sql stable security definer set search_path = '' as $$
  select l.numero_activacao, l.plano,
         (select max(f.fim) from public.licenca f where f.nif = l.nif)
  from public.licenca l
  where l.nif = upper(trim(p_nif)) and l.inicio <= current_date and l.fim > current_date
  order by l.inicio desc limit 1
$$;
revoke all on function public.estado_licenca(text) from public;
grant execute on function public.estado_licenca(text) to anon, authenticated;
