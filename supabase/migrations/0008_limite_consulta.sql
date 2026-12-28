-- Plano grátis: a consulta online dos dados só abre com um plano pago em vigor.
-- Os dados continuam a ser recebidos; voltam a aparecer quando a empresa paga.
create function public.empresa_paga(p_empresa uuid) returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (select 1 from public.empresa e join public.licenca l on l.nif = upper(trim(e.nif))
   where e.id = p_empresa and l.inicio <= current_date and l.fim > current_date)
$$;
revoke all on function public.empresa_paga(uuid) from public;
grant execute on function public.empresa_paga(uuid) to authenticated;

-- "restrictive": soma-se às permissões que já existem, não as substitui.
create policy plano_pago on public.documento as restrictive for select to authenticated
  using (public.empresa_paga(empresa_id));
create policy plano_pago on public.recibo as restrictive for select to authenticated
  using (public.empresa_paga(empresa_id));
create policy plano_pago on public.artigo as restrictive for select to authenticated
  using (public.empresa_paga(empresa_id));
create policy plano_pago on public.gestao as restrictive for select to authenticated
  using (public.empresa_paga(empresa_id));
