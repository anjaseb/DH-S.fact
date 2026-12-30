alter table public.pedido add column if not exists email text check (length(email) between 5 and 120);

create or replace function public.enviar_pedido(p_nif text, p_plano text, p_referencia text, p_email text) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if p_email is null or trim(p_email) !~ '^[^@\s?&]+@[^@\s?&]+\.[^@\s?&]+$' then
    raise exception 'Email inválido.';
  end if;
  insert into public.pedido (nif, plano, referencia, email)
  values (upper(trim(p_nif)), p_plano, upper(trim(p_referencia)), lower(trim(p_email)))
  on conflict (nif, referencia) do nothing;
end $$;
revoke all on function public.enviar_pedido(text, text, text, text) from public;
grant execute on function public.enviar_pedido(text, text, text, text) to anon, authenticated;
notify pgrst, 'reload schema';