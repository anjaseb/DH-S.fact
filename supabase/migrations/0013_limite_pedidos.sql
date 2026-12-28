-- Limite de pedidos anónimos por endereço IP.
-- Para desligar em caso de problema:
--   alter role authenticator reset pgrst.db_pre_request; notify pgrst, 'reload config';
create table public.contador (
  chave text not null,
  janela timestamptz not null,
  n int not null default 1,
  primary key (chave, janela)
);
alter table public.contador enable row level security;
revoke all on public.contador from anon, authenticated;

-- Conta um pedido na hora actual e diz se ainda está dentro do limite.
create function public.contar_pedido(p_chave text, p_max int) returns boolean
language plpgsql security definer set search_path = '' as $$
declare
  v_n int;
begin
  insert into public.contador as c (chave, janela) values (p_chave, date_trunc('hour', now()))
    on conflict (chave, janela) do update set n = c.n + 1
    returning n into v_n;
  if v_n = 1 then
    delete from public.contador where janela < now() - interval '1 day';
  end if;
  return v_n <= p_max;
end $$;
revoke all on function public.contar_pedido(text, int) from public, anon, authenticated;
grant execute on function public.contar_pedido(text, int) to service_role;

-- Corre antes de cada pedido à API. Só limita chamadas anónimas a funções.
create function public.limitar_pedido() returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_cab json := nullif(current_setting('request.headers', true), '')::json;
  v_metodo text := current_setting('request.method', true);
  v_caminho text := current_setting('request.path', true);
  v_papel text := coalesce(nullif(current_setting('request.jwt.claims', true), '')::json ->> 'role', 'anon');
  v_ip text;
  v_funcao text;
  v_max int;
begin
  if v_metodo is distinct from 'POST' or v_papel <> 'anon' then
    return;
  end if;
  v_funcao := substring(v_caminho from 'rpc/([a-z_]+)');
  -- Limites por hora e por IP, folgados porque várias lojas podem partilhar o mesmo endereço.
  v_max := case v_funcao
    when 'enviar_pedido' then 10
    when 'substituir_computador' then 20
    when 'estado_licenca' then 200
    when 'activar_computador' then 200
    when 'sincronizar' then 3000
    when 'sincronizar_gestao' then 3000
  end;
  if v_max is null then
    return;
  end if;
  v_ip := coalesce(v_cab ->> 'cf-connecting-ip', split_part(v_cab ->> 'x-forwarded-for', ',', 1), '?');
  if not public.contar_pedido(v_funcao || ':' || v_ip, v_max) then
    raise sqlstate 'PT429' using message = 'Demasiados pedidos. Tente mais tarde.';
  end if;
end $$;
grant execute on function public.limitar_pedido() to anon, authenticated, service_role;

alter role authenticator set pgrst.db_pre_request = 'public.limitar_pedido';
notify pgrst, 'reload config';
