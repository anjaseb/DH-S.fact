-- ===== 0016_endurecimento.sql =====
-- O Supabase dá EXECUTE a anon por defeito: retirar onde não é preciso.
revoke execute on function public.empresa_paga(uuid) from public, anon;
grant execute on function public.empresa_paga(uuid) to authenticated;
-- Funções criadas no futuro não ficam abertas sem um grant explícito.
alter default privileges in schema public revoke execute on functions from anon, authenticated;
alter default privileges revoke execute on functions from public;
revoke create on schema public from public, anon, authenticated;

-- A fotografia da gestão passa a ter um tamanho máximo.
create or replace function public.sincronizar_gestao(p_chave text, p_dados jsonb) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_id uuid;
begin
  select empresa_id into v_id from public.chave_sync
   where resumo = sha256(convert_to(p_chave, 'UTF8'));
  if v_id is null then
    raise exception 'Chave de sincronização inválida.' using errcode = '28000';
  end if;
  if jsonb_typeof(p_dados) is distinct from 'object' or octet_length(p_dados::text) > 5000000 then
    raise exception 'Dados de gestão inválidos ou demasiado grandes.';
  end if;
  insert into public.gestao values (v_id, p_dados)
  on conflict (empresa_id) do update set dados = excluded.dados;
end $$;

