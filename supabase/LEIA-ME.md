# Instalar o acesso online (Supabase)

1. Crie um projecto em supabase.com e guarde a senha da base de dados.
2. No **SQL Editor**, corra por ordem `0001_esquema.sql`, `0002_sincronizar.sql` e `0003_resumos.sql` (pasta `migrations`), uma vez cada.
3. Crie a empresa e guarde a chave devolvida (só aparece uma vez):
   `select public.criar_empresa('Nome da empresa', 'NIF');`
4. Em **Authentication > Users**, crie o utilizador que vai consultar (email e senha).
5. Dê-lhe acesso, trocando o email e o NIF:

       insert into public.membro (user_id, empresa_id)
       select u.id, e.id from auth.users u, public.empresa e
        where u.email = 'dono@exemplo.com' and e.nif = 'NIF';

6. Em **Authentication**, desligue o registo de novos utilizadores.

## Testar o envio

Com o endereço do projecto e a chave pública (anon ou publishable):

    curl -X POST "https://PROJECTO.supabase.co/rest/v1/rpc/sincronizar" \
      -H "apikey: CHAVE_PUBLICA" -H "Content-Type: application/json" \
      -d '{"p_chave":"CHAVE_DA_EMPRESA","p_dados":{"artigos":[{"codigo":"T1","descricao":"Teste","tipo":"produto","preco_cent":10000,"stock_milesimos":1000,"stock_minimo_milesimos":2000,"activo":true}]}}'

Deve devolver a data e hora, e o artigo deve aparecer em `stock_em_falta`.

## Segurança

- Nunca ponha no programa nem na página a chave `service_role` / `secret`.
- A chave de cada empresa não vai para o GitHub.
- Para retirar o acesso a alguém, apague a linha dele em `membro`.

## Só o administrador (migração 0005)

Depois de correr `0005_so_admin.sql`, marque no SQL Editor cada conta de administrador (troque o email):

    update public.membro set admin = true
     where user_id = (select id from auth.users where email = 'admin@exemplo.com');

Não crie contas web para balconistas.
