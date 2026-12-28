-- Caixa, compras, contas a pagar e lucro: uma fotografia por empresa, substituída em cada envio
-- (assim, o que for anulado no programa também desaparece na web).
create table public.gestao (
  empresa_id uuid primary key references public.empresa(id) on delete cascade,
  dados jsonb not null
);
alter table public.gestao enable row level security;
revoke all on public.gestao from anon, authenticated;
grant select on public.gestao to authenticated;
create policy ler on public.gestao for select to authenticated
  using (empresa_id in (select empresa_id from public.membro where user_id = (select auth.uid())));

create function public.sincronizar_gestao(p_chave text, p_dados jsonb) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_id uuid;
begin
  select empresa_id into v_id from public.chave_sync
   where resumo = sha256(convert_to(p_chave, 'UTF8'));
  if v_id is null then
    raise exception 'Chave de sincronização inválida.' using errcode = '28000';
  end if;
  insert into public.gestao values (v_id, p_dados)
  on conflict (empresa_id) do update set dados = excluded.dados;
end $$;
revoke all on function public.sincronizar_gestao(text, jsonb) from public;
grant execute on function public.sincronizar_gestao(text, jsonb) to anon;
