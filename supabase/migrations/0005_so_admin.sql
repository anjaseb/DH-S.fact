-- A consulta web é só para administradores. Contas novas não vêem nada até serem marcadas.
alter table public.membro add column admin boolean not null default false;
-- As outras políticas lêem a tabela membro, por isso herdam esta restrição.
drop policy ler on public.membro;
create policy ler on public.membro for select to authenticated
  using (user_id = (select auth.uid()) and admin);
