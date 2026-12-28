-- Passo 10.3: resumos para a página web. security_invoker: valem as permissões de quem consulta.
-- Vendas do dia: FT, FR e FA, menos as notas de crédito.
create view public.vendas_por_dia with (security_invoker = true) as
select empresa_id, data_documento,
       sum(case when tipo = 'NC' then -total_sem_iva_cent else total_sem_iva_cent end)::bigint as sem_iva_cent,
       sum(case when tipo = 'NC' then -total_iva_cent else total_iva_cent end)::bigint as iva_cent,
       sum(case when tipo = 'NC' then -total_cent else total_cent end)::bigint as total_cent,
       count(*) filter (where tipo <> 'NC') as documentos
  from public.documento
 group by empresa_id, data_documento;

create view public.por_receber with (security_invoker = true) as
select empresa_id, documento_no, data_documento, cliente_nome, total_cent, em_aberto_cent
  from public.documento
 where tipo in ('FT', 'FA') and em_aberto_cent > 0;

-- A mesma regra do programa.
create view public.stock_em_falta with (security_invoker = true) as
select empresa_id, codigo, descricao, stock_milesimos, stock_minimo_milesimos
  from public.artigo
 where activo and tipo = 'produto'
   and stock_minimo_milesimos > 0 and stock_milesimos <= stock_minimo_milesimos;

revoke all on public.vendas_por_dia, public.por_receber, public.stock_em_falta from anon, authenticated;
grant select on public.vendas_por_dia, public.por_receber, public.stock_em_falta to authenticated;
