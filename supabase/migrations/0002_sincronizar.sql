-- Passo 10.2: o programa envia os dados por esta função, com a chave da empresa.
-- A tabela das chaves guarda só o resumo (SHA-256) e ninguém a lê pela API.
create table public.chave_sync (
  empresa_id uuid primary key references public.empresa(id) on delete cascade,
  resumo bytea not null unique
);
alter table public.chave_sync enable row level security;
revoke all on public.chave_sync from anon, authenticated;

-- Só para o SQL Editor: cria a empresa (ou troca a chave) e mostra a chave uma única vez.
create function public.criar_empresa(p_nome text, p_nif text) returns text
language plpgsql security definer set search_path = '' as $$
declare
  v_id uuid;
  v_chave text := replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', '');
begin
  insert into public.empresa (nome, nif) values (p_nome, p_nif)
  on conflict (nif) do update set nome = excluded.nome
  returning id into v_id;
  insert into public.chave_sync values (v_id, sha256(convert_to(v_chave, 'UTF8')))
  on conflict (empresa_id) do update set resumo = excluded.resumo;
  return v_chave;
end $$;
revoke all on function public.criar_empresa(text, text) from public, anon, authenticated;

-- Pode repetir-se o mesmo envio sem duplicar nada. Se algo falhar, nada é gravado.
create function public.sincronizar(p_chave text, p_dados jsonb) returns timestamptz
language plpgsql security definer set search_path = '' as $$
declare
  v_id uuid;
  v_agora timestamptz := now();
begin
  select empresa_id into v_id from public.chave_sync
   where resumo = sha256(convert_to(p_chave, 'UTF8'));
  if v_id is null then
    raise exception 'Chave de sincronização inválida.' using errcode = '28000';
  end if;
  if coalesce(jsonb_array_length(p_dados->'documentos'), 0) > 500
     or coalesce(jsonb_array_length(p_dados->'recibos'), 0) > 500
     or coalesce(jsonb_array_length(p_dados->'artigos'), 0) > 500 then
    raise exception 'No máximo 500 registos de cada tipo por envio.';
  end if;

  insert into public.documento
  select v_id, x.documento_no, x.tipo, x.estabelecimento, x.data_documento, x.cliente_nome, x.cliente_nif,
         x.total_sem_iva_cent, x.total_iva_cent, x.total_cent, x.em_aberto_cent, x.referencia_no
    from jsonb_populate_recordset(null::public.documento, coalesce(p_dados->'documentos', '[]')) x
  on conflict (empresa_id, documento_no) do update
    set em_aberto_cent = excluded.em_aberto_cent; -- o resto do documento não muda depois de emitido

  insert into public.recibo
  select v_id, x.documento_no, x.data_documento, x.cliente_nome, x.total_cent, x.forma_pagamento
    from jsonb_populate_recordset(null::public.recibo, coalesce(p_dados->'recibos', '[]')) x
  on conflict (empresa_id, documento_no) do nothing;

  insert into public.artigo
  select v_id, x.codigo, x.descricao, x.tipo, x.preco_cent, x.stock_milesimos, x.stock_minimo_milesimos, x.activo
    from jsonb_populate_recordset(null::public.artigo, coalesce(p_dados->'artigos', '[]')) x
  on conflict (empresa_id, codigo) do update set
    descricao = excluded.descricao, tipo = excluded.tipo, preco_cent = excluded.preco_cent,
    stock_milesimos = excluded.stock_milesimos,
    stock_minimo_milesimos = excluded.stock_minimo_milesimos, activo = excluded.activo;

  update public.empresa set actualizado_em = v_agora where id = v_id;
  return v_agora;
end $$;
revoke all on function public.sincronizar(text, jsonb) from public;
grant execute on function public.sincronizar(text, jsonb) to anon;
