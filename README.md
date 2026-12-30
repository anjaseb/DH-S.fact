# DH s.fact

Sistema de facturação para lojas e empresas em Angola (aplicação desktop, Tauri). O nome oficial é **DH s.fact**. Alguns identificadores técnicos continuam `fiskora` (base de dados, cópias de segurança, identificador e repositório), para que os dados e as actualizações já instaladas continuem a funcionar.

## Fase DH s.fact (11 passos)

1. **Nome, logótipo, factura a funcionar com QR (feito).** Ver "Passo 1 da fase DH s.fact" abaixo.
2. **Impressão (A4, talão de 80 mm e de 58 mm), PDF e cálculo do troco (feito, por testar).** Ver "Passo 2 da fase DH s.fact" abaixo.
3. **Perfis: balconista e administrador, gestão de utilizadores e a opção Administração (feito, por testar).** Ver "Passo 3 da fase DH s.fact" abaixo.
4. Compras, fornecedores, custos, stock e alerta de stock mínimo.
   - Fornecedores **feito, por testar** (só o administrador; acrescenta a tabela `fornecedor`, migração 9). Compras **feito, por testar** (só o administrador; migração 13; um produto por registo; pode anular-se, migração 19).
   - Stock e stock mínimo **feito, por testar** (migração 11): aviso nos Artigos e no Painel; valor do stock e lista a repor nos Artigos. 
   - Baixa automática **feita, por testar** (migração 12): factura e factura-recibo descontam, a nota de crédito repõe. A factura de adiantamento não mexe no stock. O stock pode ficar negativo para não impedir vendas.
   - Preço de custo no artigo **feito, por testar** (só o administrador; migração 10). O relatório de lucro bruto está no passo 7.
5. Caixa diário e fecho por balconista, entradas e saídas, contas a pagar, pró-forma, guia de transporte e envio por WhatsApp.
   - WhatsApp **feito, por testar**: botão no detalhe do documento; envia um resumo em texto (o PDF anexa-se à mão).
   - Entradas e saídas de caixa **feito, por testar** (migração 14). O saldo inclui as vendas em numerário (migração 15, forma de pagamento na factura-recibo).
   - Fecho de caixa **feito, por testar** (migração 16): compara o dinheiro contado com o numerário do dia de cada utilizador.
   - Guia de transporte **feita, por testar**: impressão simples sem valor fiscal (não é gravada nem numerada).
   - Contas a pagar **feito, por testar** (só o administrador; migração 17).
   - Pró-forma **feita, por testar**: botão "Ver pró-forma" na Nova factura. Só se imprime ou guarda em PDF; não fica gravada nem numerada.
6. Vendas: leitor de código de barras (**feito, por testar**), devoluções parciais; várias taxas de IVA (já existiam, no formulário do artigo).
   - Devolução parcial **feita em versão simples, por testar**: anular com nota de crédito e depois "Copiar para nova factura". A nota de crédito parcial está **feita, por testar** (migração 20): escolhe-se a quantidade por linha; repõe o stock, baixa o valor em aberto e, nas vendas em numerário, sai da caixa como devolução. Documentos com recibos continuam sem nota de crédito.
   - Na Nova factura, o campo "Código de barras" procura o artigo pelo **código do artigo**: registe o código de barras como código. Ler outra vez soma 1 à quantidade.
7. Exportação para Excel (.xlsx) e relatórios de custos e lucro.
   - Excel **feito, por testar na aplicação**: botão "Exportar Excel" nos Relatórios. Custos e lucro dependem do passo 4.
   - Relatório de lucro bruto **feito, por testar** (menu Lucro; migração 18).
8. Facturas de compra: leitura do QR **feita, por testar** (nas Compras; preenche fornecedor e número). Obter da AGT: os serviços documentados consultam as facturas emitidas pela empresa; para as recebidas há o `validarDocumento` (confirmar/rejeitar pelo número), a fazer na Fase AGT.
9. Facturas em papel: importar PDF ou fotografia, OCR e confirmação antes de gravar.
   - PDF digital, fotografias e PDF digitalizados **feito, por testar na aplicação** (Compras). O OCR (Tesseract.js) é copiado por `ferramentas/copiar-ocr.mjs` antes de compilar. Depois desta alteração, correr outra vez **Fixar versões**.
10. Acesso online só de leitura: servidor (Supabase).
    - 10.1 Base de dados e permissões (`supabase/migrations/0001_esquema.sql`): **feito, por testar**.
    - 10.2 Receber os dados do programa (`0002_sincronizar.sql`, chave por empresa): **feito, por testar**.
    - 10.3 Resumos (`0003_resumos.sql`) e guia (`supabase/LEIA-ME.md`): **feito, por testar**.
11. Acesso online só de leitura: ligação da aplicação e página web.

### Fase AGT (no fim, depois do passo 11)

1. Correr `ferramentas/gerar-chaves-produtor.mjs` e guardar a chave privada fora do repositório.
2. Pedir as credenciais de produtor (produtores.dfe.dcrr.agt@minfin.gov.ao), com a lista oficial de exigências, e perguntar se a senha da API pode ser distribuída aos clientes. Se não puder, o envio passa por um servidor do produtor.
3. Registar o software no Portal do Parceiro e enviar a chave pública.
4. Testar na homologação, corrigir o que for rejeitado e testar de novo (`docs/homologacao.md`).
5. Submeter e receber o número de certificação.
6. Correr `ferramentas/assinar-software.mjs`, que cria `software-assinado.json`.
7. Pôr o `software-assinado.json` na raiz do projecto e compilar: entra no instalador (**feito, por testar**) e o cliente não o vê. Publicar. Cada versão nova pede uma nova assinatura.

Até ao passo 5 o programa só serve para demonstração, sem valor fiscal.

### Primeira utilização no cliente (feito em parte, por testar)

Feito: escolha entre experiência (base de dados à parte, sem envios) e real; no modo real já não se criam chaves nem séries locais. O quadro "Primeiros passos" no Painel (só o administrador, modo real) pede a chave do cliente, os estabelecimentos e as séries: **feito, por testar**.

- Escolher entre experiência (sem valor fiscal, sem envio, base de dados separada) e real.
- Pedir nome, NIF e morada da empresa, estabelecimentos, chave de assinatura do cliente, administrador e senha.
- No modo real, não criar chaves nem séries locais; as séries pedem-se à AGT.
- O cliente adere antes à facturação electrónica no portal da AGT, obtém a sua chave e regista cada estabelecimento.
- A chave do produtor nunca vai no programa. A chave de um cliente nunca se usa noutro.

### Passo 2 da fase DH s.fact

- Na pré-visualização escolhe-se A4, talão 80 mm ou talão 58 mm. A escolha fica guardada no computador.
- PDF: na janela de impressão, escolher "Guardar como PDF".
- Troco: aparece na Nova factura (só em factura-recibo) e no registo de pagamento. Em numerário, **sai na factura-recibo impressa logo após a venda** (A4 e talão); não fica gravado, por isso não sai depois de fechar o programa.
- **Por testar:** compilar no GitHub e imprimir numa impressora térmica real de 80 mm e de 58 mm (margens, corte e leitura do QR).

### Passo 3 da fase DH s.fact

Feito antes do passo 2, que fica por fazer.

- **Administrador:** tudo, incluindo o novo ecrã Administração (criar utilizadores, activar ou desactivar, mudar senhas).
- **Balconista** (`operador` na base de dados): emite documentos, regista clientes e pagamentos, consulta artigos e documentos. Não altera artigos nem preços, não anula documentos e não vê contratos, relatórios nem definições. As restrições são verificadas também no Rust.
- **Por testar:** compilar no GitHub; criar um balconista, entrar com ele e confirmar o que vê e o que é recusado.

### Passo 1 da fase DH s.fact

- **Nome:** todo o texto visível, o título da janela e o instalador passam a dizer DH s.fact. O identificador técnico (`ao.fiskora.desktop`) não mudou, por isso a base de dados e as cópias existentes são encontradas na mesma. Os nomes do fluxo de trabalho no GitHub (por exemplo, o artefacto `fiskora-instalador-windows`) também não mudaram.
- **O botão «Emitir» funciona logo (agora só no modo de experiência).** Antes era preciso importar uma chave de assinatura e registar séries à mão. Agora, ao configurar o programa ou ao iniciar sessão, o programa cria o que falta (`emissao.rs`): uma **chave local** (RSA 2048) e uma série por tipo (FT, FR, FA, NC, RG) para o ano e para cada estabelecimento, por exemplo `FT2026DH`. A primeira vez demora alguns segundos. Não mexe em chaves nem em séries que já existam.
- **Sem valor fiscal.** Esta chave e estas séries não estão registadas na AGT: as folhas continuam a dizer «DOCUMENTO SEM VALOR FISCAL» enquanto não houver número de certificação, e o código QR existe mas só valida na AGT quando se fizer essa parte. Em Definições, a chave local aparece como tal. Ao importar a chave verdadeira, a marca «local» desaparece; as séries locais devem então ser desactivadas e pedidas à AGT.
- **Factura com QR e logótipo.** Depois de emitir, a factura (ou o recibo) abre logo em pré-visualização, pronta a imprimir, com o logótipo, o QR e o código hash. Por omissão usa-se o monograma «DH», sem descrição. Em Definições > Logótipo da empresa o administrador carrega o logótipo verdadeiro (PNG ou JPEG até 400 KB).
- Código novo: `emissao.rs`, `marca.rs` e `src/js/marca.js`.


## Estado

- Passo 1: esqueleto da aplicação e compilação automática.
- Passo 2: base de dados local cifrada (SQLCipher), empresa, estabelecimentos, séries e utilizadores, com configuração inicial e início de sessão.
- Passo 3: clientes e artigos (produtos e serviços), ligados ao ecrã Nova factura.
- Passo 4: documentos (factura, factura-recibo, factura de adiantamento e nota de crédito), numeração por série, documentos imutáveis e anulação por nota de crédito.
- Passo 8: impressão e PDF (A4) de facturas, notas de crédito e recibos, com o código QR da AGT.
- Passo 7: contratos e facturação recorrente (o DH s.fact prepara as facturas de cada período; quem usa o programa confirma e emite).
- Passo 6: pagamentos e recibos (RG) que regularizam facturas, com estado de pagamento (por receber, parcial, pago).
- Passo 11: cópia de segurança com senha, restauro, cópia automática diária e aviso de cópia em atraso (parte 1); actualizações assinadas do programa (parte 2, ver "Actualizações" abaixo). A parte 2 só fica a funcionar depois de gerar a chave de actualização e criar os segredos no GitHub (passos em `ferramentas/LEIA-ME.md`).
- Passo 9 e comunicação de séries: envio à AGT (fila, pedidos, estado de validação, envio automático) e pedido de séries, seguindo a documentação oficial da AGT. Ver "Envio à AGT (passos 9 e 12)" abaixo.
- Passo 10: ficheiro SAF-T (AO) de um mês ou do ano, e relatórios (IVA, vendas por cliente e por artigo, por receber, recebimentos) com exportação CSV. Ver "SAF-T e relatórios (passo 10)" abaixo.
- Passo 5: assinatura digital JWS (RS256) segundo a documentação da AGT, e importação da chave de assinatura do contribuinte. Cada documento emitido é assinado no momento da emissão.

Todos os ecrãs mostram dados reais da base de dados. Só no modo navegador ("Ver só o layout") o Painel e os Envios à AGT mostram dados de demonstração, assinalados no ecrã.

- **Painel**: facturado e recebido no mês e total por receber (sem notas de crédito nem documentos anulados), documentos recentes, facturação dos últimos 6 meses e a lista "Precisa da sua atenção" (falta de chave de assinatura, de número de certificação ou de cópia de segurança, facturas de contratos por emitir, documentos por enviar). Os valores calculam-se sobre os 500 documentos mais recentes.
- **Envios à AGT**: a fila de envio (Por enviar, Enviado, Validado, Rejeitado), o botão "Enviar agora", a ligação e o SAF-T. Só envia depois de configurado em Definições > Ligação à AGT. Ver "Envio à AGT (passo 9)" abaixo. O indicador do topo diz "Sem ligação à AGT" enquanto não estiver configurado.

## Onde ficam os dados

Ficheiro `fiskora.db`, em `%APPDATA%\ao.fiskora.desktop\`. Está cifrado (SQLCipher, chave de 256 bits). A chave é gerada na primeira execução e guardada no Gestor de Credenciais do Windows, nunca em ficheiro nem no repositório.

Atenção: a chave está ligada ao utilizador do Windows. Se o Windows for reinstalado ou o ficheiro for copiado para outro computador, a base não abre sem a chave. Para não depender desta chave, faça cópias de segurança com senha (ver "Cópias de segurança" abaixo): a cópia abre em qualquer computador só com a senha. Não apague o ficheiro nem a credencial `ao.fiskora.desktop`.

## Documentos (passo 4)

- `documentNo` = tipo, espaço, série, barra, número (por exemplo `FT FT2026A/1`). A numeração é sequencial por série e feita numa só transacção com a gravação e a assinatura: se algo falhar, nada fica gravado e não se perde número.
- Um documento emitido não se altera nem se apaga (gatilhos na base de dados). Anula-se com uma nota de crédito que repete todas as linhas; só uma por documento. Há também nota de crédito parcial, por quantidade em cada linha.
- O documento guarda uma cópia dos dados do cliente, da empresa e dos artigos no momento da emissão.
- Sem cliente, a factura é para consumidor final (NIF 999999999, país AO).
- Valor da linha truncado ao cêntimo; IVA da linha por excesso; total do imposto = soma dos impostos das linhas.
- Data do documento: não pode ser futura nem anterior à do último documento da mesma série.
- O preço vem do artigo e não se altera na factura. Há desconto por linha; o valor descontado vai em `settlementAmount` (a confirmar na homologação).
- Sem chave de assinatura importada não se emite nada.

A confirmar na homologação ou nos anexos da AGT:

1. `companyName` na assinatura do documento: usei o nome do **cliente**, como no exemplo da AGT, embora o texto diga "contribuinte".
2. Códigos de isenção (3 caracteres), tipos de taxa (NOR, INT, RED, ISE, OUT) e tipos de operação (SG para serviços, TB para bens): só se verifica o formato; as tabelas oficiais estão nos anexos.
3. Arredondamento: o IVA calcula-se sobre o valor da linha já truncado.
4. Séries: o número de documento tem de ter pelo menos 8 caracteres; as séries reais pedem-se à AGT em Definições > Séries ("Pedir série à AGT"), ou registam-se à mão se já tiverem sido atribuídas.

## Impressão e PDF (passo 8)

- Em Documentos e em Pagamentos, "Ver" abre o documento e o botão **Imprimir / PDF** mostra a folha A4. Na janela de impressão do Windows escolhe-se a impressora ou "Guardar como PDF" (ou "Microsoft Print to PDF"). O DH s.fact não grava o ficheiro PDF por si: é o Windows que o faz.
- A folha mostra: emitente (nome, NIF, morada, contacto), cliente (nome, NIF, morada), tipo e número do documento, data, linhas, resumo do IVA por taxa com o motivo de isenção, totais, referência e motivo nas notas de crédito, forma de pagamento e documentos regularizados nos recibos, identificação do software e o QR.
- Tudo o que se imprime vem do que ficou gravado na emissão. Por isso a morada do cliente e a da empresa passaram a ser copiadas para cada documento; documentos emitidos antes deste passo usam a morada actual da empresa e não mostram a do cliente.
- Enquanto o número de certificação da AGT não estiver preenchido (Definições > Certificação do programa), todas as folhas mostram a faixa "DOCUMENTO SEM VALOR FISCAL". O número escreve-se tal como a AGT o atribuir; nada é inventado.
- QR: modelo 2, correcção de erros M, modo byte, UTF-8, URL `https://quiosqueagt.minfin.gov.ao/facturacao-eletronica/consultar-fe?emissor=<NIF>&document=<documentNo>` com `%20` no lugar dos espaços. Foi verificado que o código impresso se lê e devolve exactamente esse URL.

A confirmar com a AGT:

1. A especificação pede "versão 4 (33x33)", mas esse URL (cerca de 110 caracteres) não cabe na versão 4 com correcção M (62 bytes). O DH s.fact usa a menor versão em que cabe (7 para os exemplos), o que se lê sem problema.
2. A especificação indica o ficheiro "PNG 350x350 px". Na folha, o QR é desenhado em vector com o mesmo conteúdo, que não perde nitidez ao imprimir.
3. O logótipo da AGT sobre o QR não foi incluído (a especificação fala em "poderá"; não o tenho). Se for obrigatório, acrescenta-se.
4. "Código hash" no documento impresso: o art. 10.º do Regime Jurídico das Facturas pede-o. Passou a imprimir-se um extracto de 4 caracteres da assinatura do documento (posições 1, 11, 21 e 31, como no regime anterior). A regra exacta de DE 683/25 não consegui ler: confirmar com a AGT (ver "Decisão sobre o hash encadeado").
5. Não há marcação "Original" / "Duplicado".
6. A impressão usa `window.print()` do WebView2: testar no Windows, incluindo "Guardar como PDF".

### Menções na impressão — por testar

- "Original" na primeira impressão e "2.ª via, em conformidade com a original" nas seguintes (art. 7.º, n.os 4 e 5). Conta como impresso ao carregar em "Imprimir / Guardar PDF", mesmo que a janela seja cancelada. Imprimir por outra via (Ctrl+P) não fica registado.
- Os documentos anteriores a esta versão saem como 2.ª via.
- Total por extenso (art. 10.º, n.º 1, alínea d). O preço unitário por extenso não é impresso: confirmar com a AGT se é exigido.

## Contratos (passo 7)

- Um contrato liga um cliente a artigos com quantidades, facturados de 1, 2, 3, 6 ou 12 em 12 meses, com início, fim opcional e "facturar a partir de" opcional.
- O DH s.fact **prepara** as facturas devidas (caixa "Facturas a emitir") e você escolhe a série, confirma e emite. Não emite sozinho: o programa só corre com o computador ligado e uma factura fiscal não deve sair sem confirmação.
- Os períodos contam-se sempre a partir da data de início (31 Jan, 28 Fev, 31 Mar...), por isso não "derivam". Cada período só se factura uma vez (índice único na base de dados).
- A factura leva a data de hoje; a descrição de cada linha indica o período facturado, por exemplo "Limpeza mensal (01/2027)".
- O preço vem do artigo. Para um preço acordado com um cliente, crie um artigo próprio.
- Suspender não gera facturas; ao retomar indica-se a data a partir da qual volta a facturar (os períodos intermédios não se facturam). Terminar é definitivo.
- Depois de haver facturas, já não se muda o cliente, o estabelecimento, a periodicidade nem o início; descrição, artigos, quantidades e fim podem mudar e só valem para as facturas seguintes.
- Se uma factura de contrato for anulada com nota de crédito, o período continua marcado como facturado: emita uma factura manual para o corrigir.
- Ainda não existe: actualização automática de preços (índices, câmbio em dólares), pró-rata e descontos.

## Pagamentos e recibos (passo 6)

- Em Pagamentos escolhe-se o cliente, as facturas em aberto a regularizar (total ou parcialmente), a forma de pagamento e a referência. Emite-se um recibo do tipo **RG**, numerado, assinado e gravado de uma só vez. Precisa de uma série do tipo RG (registada em Definições).
- O valor do recibo é a soma dos valores atribuídos às facturas. Não há troco nem crédito do cliente: se o cliente pagou a mais, a diferença não entra aqui (seria uma factura de adiantamento).
- Regulariza facturas (FT) e facturas de adiantamento (FA) do mesmo cliente, não anuladas, nunca acima do valor em aberto. A factura-recibo (FR) já nasce paga.
- Um recibo emitido não se altera nem se apaga. Um recibo pode ser estornado (administrador); o documento com recibos só se anula depois do estorno. O estorno de um recibo já enviado ainda não é comunicado à AGT: o ecrã Envios à AGT assinala-o.
- A data do recibo não pode ser futura, nem anterior à da factura nem à do último recibo da série.
- Emita o recibo só depois de confirmar que o dinheiro entrou na conta.

A confirmar nos anexos ou na homologação (não consegui abrir a página completa da AGT sobre recibos):

1. Tipo de documento: usei **RG** (recibo geral / outros recibos). O **RC** é "recibo em numerário" e pode aplicar-se ao regime de IVA de caixa; o **AR** é aviso de cobrança/recibo.
2. `documentTotals` dos recibos: assino imposto 0 e o valor recebido como total. O texto da AGT trata os recibos à parte, mas não consegui ler como.
3. O objecto `paymentReceipt` (lista de documentos regularizados, com o número em `OriginatingON` e o valor a regularizar) é montado ao enviar (passo 9), com uma estrutura provisória.
4. Formas de pagamento: rótulos internos; falta a correspondência com os códigos da AGT.

## Cópias de segurança (passo 11)

- **Fazer cópia** (Definições > Cópia de segurança, só o administrador): o DH s.fact pede uma senha (mínimo 10 caracteres, repetida) e depois abre a janela do Windows para escolher onde guardar o ficheiro `.fiskora-copia`. A cópia é a própria base de dados cifrada, voltada a cifrar com essa senha (SQLCipher, PBKDF2-HMAC-SHA512). Leva tudo: documentos, recibos, clientes, utilizadores e a chave de assinatura do contribuinte. Por isso tem de ser guardada fora do computador (disco externo, outro local seguro) e a senha anotada à parte: sem a senha não há como abrir a cópia.
- **Restaurar**: Definições > Restaurar de uma cópia, ou, num computador novo, no ecrã de configuração inicial ("Já usava o DH s.fact noutro computador?"), ou no ecrã de erro quando a base não abre (por exemplo, Windows reinstalado, sem a chave no cofre). Escolhe-se o ficheiro e escreve-se a senha; o DH s.fact mostra a empresa a que a cópia pertence e pede confirmação. A cópia é voltada a cifrar com a chave deste computador e substitui a base de dados. Depois inicia-se sessão com um utilizador da cópia.
- Os dados que estavam antes **nunca se apagam**: ficam postos de lado em `%APPDATA%\ao.fiskora.desktop\` com o nome `fiskora.db.antes-do-restauro-<número>`. Se a substituição falhar, tudo volta ao que estava.
- Com dados já configurados, só o administrador restaura. Sem dados (primeira utilização, ou base que não abre) qualquer pessoa pode, porque não há nada que se perca.
- Uma cópia feita por uma versão mais antiga abre e é actualizada; uma feita por uma versão mais recente é recusada (actualize o programa).
- **Cópia automática**: uma vez por dia, ao arrancar e antes de qualquer actualização da base, o DH s.fact guarda uma cópia do ficheiro em `copias-automaticas\` (as 7 mais recentes). Estas usam a chave deste computador: servem para um erro do programa ou uma actualização falhada, **não** para perder o computador. Não se restauram pelo ecrã; para as usar é preciso apoio técnico (fechar o programa e substituir `fiskora.db`).
- Em Definições aparece a data da última cópia e um aviso se tiver 7 dias ou mais, ou se nunca foi feita.
- O número do documento seguinte vem da própria base: depois de restaurar, a numeração continua onde a cópia estava. **Documentos emitidos depois da cópia perdem-se com o restauro.** Por isso convém copiar com frequência (de preferência ao fim de cada dia de trabalho) e nunca emitir em dois computadores com a mesma série.

## Actualizações (passo 11, parte 2)

- Definições > Actualizações do programa (só o administrador): **Procurar actualizações** pergunta ao servidor se há versão mais recente; se houver, aparece **Instalar a versão X e reiniciar**. Nada se procura nem se instala sozinho.
- Cada versão é assinada com a chave privada de actualização (que nunca está no repositório). O programa traz a chave pública (`plugins.updater.pubkey` em `tauri.conf.json`) e **recusa** qualquer ficheiro cuja assinatura não confira. A rede é usada só pelo lado Rust: a política de segurança da interface continua sem abrir nenhum endereço.
- Ao instalar, deixa-se um marcador; no arranque seguinte o programa guarda uma cópia automática nova (`fiskora-<data>-actualizacao.db`, mesmo que já exista a do dia) antes de migrar a base de dados.
- Onde ficam as versões: Releases do GitHub. O endereço `releases/latest/download/latest.json` só funciona se o repositório for **público**; se for privado, é preciso outro sítio (altere `plugins.updater.endpoints`).
- Publicar: criar a etiqueta `vX.Y.Z` com a versão igual nos três ficheiros; o workflow "Publicar versão" compila, assina e cria a Release. Falha cedo, com mensagem, se a versão, a chave pública ou os segredos não estiverem certos.
- Enquanto a chave pública for o texto de exemplo, o botão diz que as actualizações ainda não estão configuradas. A compilação normal (`Compilar DH s.fact`) não precisa da chave privada.

A confirmar no primeiro teste real:

1. O comportamento no Windows com `installMode: passive` (o instalador fecha o programa e reabre-o).
2. Que `latest.json` e o `.sig` ficam acessíveis no endereço configurado.
3. Para testar de ponta a ponta é preciso instalar uma versão e publicar outra mais alta.

## SAF-T e relatórios (passo 10)

**SAF-T (AO)**: Envios à AGT > Exportar SAF-T (só o administrador). Escolhe-se o ano e o mês (ou "Ano inteiro"), o DH s.fact pede onde guardar o ficheiro `.xml` e grava-o. O ficheiro leva, do período escolhido (todo no mesmo ano):

- cabeçalho (empresa, período, `TaxAccountingBasis` F, moeda AOA, programa e versão, número de certificação, NIF e nome do produtor);
- clientes e artigos usados nos documentos, e a tabela de impostos (taxas usadas);
- facturas (FT, FR, FA) e notas de crédito (NC), com linhas, isenções, totais e referência ao documento anulado; o valor da linha vai em `CreditAmount` nas facturas e em `DebitAmount` nas notas de crédito;
- recibos (RG), com os documentos que regularizam.

Tudo vem do que ficou gravado na emissão. O XML escreve-se no próprio programa, sem dependências novas, e todo o texto é escapado. Datas de registo na hora de Angola (UTC+1).

Antes de exportar, preencha em Definições > Certificação do programa o **número de certificação** e o **nome e NIF do produtor**. Sem eles o ficheiro leva `0` nesses campos e o DH s.fact avisa no ecrã. Enquanto não houver resposta da AGT, o aviso de que o ficheiro ainda não foi validado aparece sempre.

**A confirmar com o esquema XSD oficial e a AGT** (não consegui o XSD ao escrever este passo; a estrutura segue o SAF-T português 1.04_01 em que o SAF-T (AO) 1.01_01 se baseia). Está tudo em `saft.rs`, em constantes e funções pequenas:

1. Espaço de nomes `urn:OECD:StandardAuditFile-Tax:AO_1.01_01`, versão `1.01_01`, ordem e obrigatoriedade dos elementos.
2. `Hash` leva a parte da assinatura do JWS do documento e `HashControl` leva `1` (convenção provisória; ver "Decisão sobre o hash encadeado" e as perguntas à AGT). O tamanho máximo do `Hash` no esquema pode ser menor que os 342 caracteres de uma assinatura RSA de 2048 bits.
3. `CompanyID` leva o NIF; a morada da empresa vai só em `AddressDetail`, com `City` "Desconhecido" (o DH s.fact guarda uma só morada). `TaxEntity` é "Global".
4. Identificador do cliente: o número interno, e `CF` para consumidor final. `AccountID` é "Desconhecido".
5. Mecanismos de pagamento: Numerário NU, Transferência bancária TB, Multicaixa/TPA MB, Cheque CH, Outro OU (códigos do SAF-T português).
6. Recibos: `TaxPayable` 0, `NetTotal` e `GrossTotal` iguais ao valor recebido. A referência do pagamento vai em `Description`.
7. Todos os documentos vão com estado `N` (normal): uma factura anulada continua `N` e a nota de crédito a compensa. As facturas-recibo não levam o elemento `Payment` (não guardam a forma de pagamento).
8. Não há ficheiros por estabelecimento nem movimentos de stock (o DH s.fact não tem stock).

**Relatórios** (menu Fiscal > Relatórios; qualquer utilizador). Escolhe-se o ano e o mês e o tipo de relatório; "Exportar CSV" grava um ficheiro com `;` como separador e vírgula decimal, que o Excel em português abre directamente.

- **IVA**: incidência e IVA por taxa e motivo de isenção.
- **Vendas por cliente** (agrupadas pelo NIF) e **por artigo** (quantidades e valores).
- **Por receber**: facturas e adiantamentos com valor em aberto, hoje, por idade (até 30, 31 a 60, 61 a 90, mais de 90 dias). A idade conta-se desde a data do documento: o DH s.fact ainda não guarda datas de vencimento.
- **Recebimentos**: recibos por forma de pagamento e facturas-recibo.

As notas de crédito entram com sinal negativo, por isso uma factura e a sua nota de crédito no mesmo período somam zero. Se a nota de crédito for de um período seguinte, corrige esse período (é assim que a declaração do IVA a trata, mas confirme com o contabilista). Os valores são os gravados em cada documento, nunca recalculados. No CSV, texto que começa por `=`, `+`, `-` ou `@` leva um apóstrofo à frente, para o Excel não o tratar como fórmula.

## Envio à AGT (passos 9 e 12)

Baseado na **documentação oficial da AGT** (Portal do Parceiro / Quiosque AGT, "Facturação Electrónica"). Está em `agt.rs`.

**Fila.** Cada documento e cada recibo emitido ganha uma linha na tabela `envio` (gatilhos na base de dados; o código de emissão não mudou). Estados: **Por enviar** (ou a repetir), **Enviado** (aceite, a aguardar validação), **Validado**, **Rejeitado**.

**Como a AGT funciona** (oficial):
- autenticação **Basic** (utilizador e senha que a AGT dá ao produtor, por pedido a produtores.dfe.dcrr.agt@minfin.gov.ao);
- endereços: homologação `https://sifphml.minfin.gov.ao/sigt/fe/v1`, produção `https://sifp.minfin.gov.ao/sigt/fe/v1`, mais o nome do serviço (`registarFactura`, `obterEstado`, `solicitarSerie`);
- o registo é **assíncrono**: `registarFactura` devolve um `requestID` e a validação vê-se depois com `obterEstado` (`resultCode` 0, 1 ou 2: concluído, com `documentStatusList` V ou I por documento; 7 pedido prematuro, 8 em curso, 9 cancelado);
- um documento inválido com o erro E09 já foi validado noutro pedido (`successRequestID`): conta como validado;
- documentos enviados com mais de 24 horas de atraso ficam válidos **com penalização**: o DH s.fact avisa no painel e envia logo depois de emitir.

**Enviar agora** monta um pedido por documento, envia-o, e depois pergunta o estado dos já aceites. Regras:
- sem ligação, ou 401, 403, 404, 408, 429 ou erro do servidor: fica **Por enviar** e repete-se; na primeira falha de ligação pára;
- HTTP 400 com `errorList` (cada erro com `idError` e `descriptionError`): fica **Rejeitado**, com o motivo; só volta à fila se a pessoa carregar em "Tentar de novo";
- ordem de emissão, um documento por pedido (a AGT aceita até 30), e só um pedido à AGT de cada vez; a base de dados não fica bloqueada à espera da rede.

**Séries.** Definições > Séries > **Pedir série à AGT** (`solicitarSerie`, série do regime normal): a AGT atribui o código e a gama de números, e o DH s.fact regista a série. Só se aceita uma gama que comece em 1. "Registar à mão" fica para séries já atribuídas por outra via.

**Configuração** (Definições > Ligação à AGT, só o administrador): ambiente (com o endereço oficial já preenchido), envio automático (de 2 em 2 minutos, ao entrar e logo depois de emitir), utilizador e senha da AGT (na base cifrada) e a **assinatura do software** (o ficheiro de `ferramentas/assinar-software.mjs`, com `productId`, `productVersion` e `softwareValidationNumber`). Guardar o ambiente de produção pede confirmação. Sem tudo isto preenchido o ecrã diz o que falta e nada é enviado.

**O que NÃO está feito:**
- série de contingência, a consulta de documentos (`consultarFactura`) e a confirmação ou rejeição (`validarDocumento`);
- a correcção (`documentStatus` C) de recibos e notas de crédito rejeitados; nas facturas há o botão "Corrigir" (por testar na homologação);
- mais de um documento por pedido.

**Ver séries na AGT** (`listarSeries`): feito, por testar. Só consulta, não regista. A confirmar: o `jwsSignature` assina só o NIF.

**A CONFIRMAR na homologação** (a documentação oficial não o mostra de forma completa). Está em `agt.rs`, marcado `A CONFIRMAR`:
1. `referenceInfo` (`reference` e `reason`) em cada linha da nota de crédito.
2. A estrutura de `paymentReceipt.sourceDocuments` dos recibos (`lineNumber`, `sourceDocumentID` com `OriginatingON` e `documentDate`, `creditAmount`).
3. `seriesYear` como número (a tabela diz inteiro, os exemplos usam texto) e `establishmentNumber` como texto.
4. As linhas levam só os campos que a documentação mostra (`lineNumber`, `operationType`, `productCode`, `productDescription`, `quantity`, `unitOfMeasure`, `unitPrice`, `unitPriceBase`, `debitAmount` ou `creditAmount`, `taxes`); a isenção vai só com `taxExemptionCode`.
5. Se `settlementAmount`, `taxPointDate` ou outros campos opcionais forem exigidos.
6. A versão `2.0` do esquema (um exemplo da documentação mostra `1.2`).
7. Um endereço de registo em que a documentação, num ponto, mostra `/sigt/fe/ws/v1/`: o DH s.fact usa `/sigt/fe/v1/` como no resto.

Se um destes pontos estiver errado, o efeito esperado é a AGT rejeitar o pedido (nunca perder um documento): o documento fica Rejeitado com a mensagem recebida, e corrige-se `agt.rs`. Os envios em curso quando o programa fecha podem ficar a repetir: se a AGT já tinha registado o documento, a resposta é E09 e conta como validado.

## Contingência (art. 18.º do DP 71/25) — feito, por testar

Para emitir sem comunicação com a AGT. O administrador liga e desliga no botão **Contingência** (pede confirmação); enquanto está ligado, todos vêem "CONTINGÊNCIA LIGADA".

- Os documentos e recibos emitidos com o modo ligado ficam marcados e saem com a menção "Emitido em contingência, pendente de autorização" até a AGT os validar.
- Entram na fila de envio normal. Depois de desligar, há que enviar os pendentes.
- **Informar a AGT é com o contribuinte** (art. 18.º, n.º 4): o programa só avisa.
- O programa não liga o modo sozinho quando a ligação falha.
- Por confirmar: se a AGT exige série própria ou um campo próprio no envio (ver `docs/homologacao.md`, pergunta 29).

## Assinaturas (passo 5)

Fonte: documentação oficial da AGT (quiosqueagt.minfin.gov.ao, "Estrutura das Assinaturas Digitais" e "Registar Factura").

- Três assinaturas, todas JWS RS256 (RSA + SHA-256, chave de pelo menos 2048 bits, Base64URL sem "="):
  `jwsDocumentSignature` (chave do contribuinte, emitida pela AGT), `jwsSignature` (pedido, chave do contribuinte) e `jwsSoftwareSignature` (chave do produtor).
- A chave do contribuinte importa-se em Definições > Chave de assinatura. Fica na base de dados cifrada e nenhum comando a devolve à interface. Ao substituir, a anterior é apagada daqui.
- A chave do produtor nunca vai no programa. A assinatura do software calcula-se à parte com `ferramentas/` (ver `ferramentas/LEIA-ME.md`).
- Hash encadeado: ver "Decisão sobre o hash encadeado" abaixo.

Pontos a confirmar no ambiente de homologação (a documentação da AGT não é coerente):

1. Cabeçalho JWS: usa-se `{"typ":"JOSE","alg":"RS256"}`, como nos exemplos oficiais da AGT (o exemplo de `jwsSoftwareSignature` reproduz-se byte a byte com a ferramenta do produtor). Para os documentos o exemplo oficial não mostra o cabeçalho, por isso confirmar. Está numa só constante (`CABECALHO` em `assinatura.rs` e em `ferramentas/assinar-software.mjs`).
2. `documentTotals`: o texto manda incluí-lo na assinatura do documento; o exemplo da AGT não o inclui.
3. O campo `jwsDocumentSignature` aparece com tamanho fixo de 256, o que não cabe num JWS completo; provavelmente refere-se à assinatura em bruto (RSA 2048 bits).
4. Formato dos números (`385000.5` ou `385000.50`) nos totais assinados.

## Importação da chave sem cabeçalho (por compilar e testar)

Além do PEM, a chave privada pode ser colada só em Base64, sem as linhas `BEGIN` e `END`. O guia rápido da AGT mostra que a chave se copia no portal, mas não mostra em que formato: testar com uma chave real.

## Data, hora e local da operação (por testar)

Na Nova factura (FT, FR e FA) indica-se quando e onde os bens foram entregues ou o serviço prestado (art. 10.º do DP 71/25). Sem preencher, ficam a data do documento com a hora da emissão e a morada do estabelecimento. Imprime em A4 e talão (migração 31). As notas de crédito e os recibos não levam estes campos, tal como os documentos emitidos antes. O envio à AGT não mudou.

## Bloqueio por utilizador e relógio (por testar)

À quinta senha errada bloqueia só esse utilizador (60 s, depois o dobro em cada bloqueio, até 15 minutos; migração 32). Ao emitir uma factura, o programa avisa se o relógio está atrasado em relação à última emissão ou se passaram mais de 7 dias. É um aviso: não impede a emissão.

## Envio online só das alterações (por compilar e testar)

O envio automático manda só os documentos, recibos e artigos novos ou alterados (migração 33). O resumo de gestão vai inteiro, e só quando muda. O botão de envio manual manda sempre tudo: usar depois de restaurar uma cópia ou se o servidor perder dados. Mudar o endereço ou a chave também reenvia tudo. Não é preciso alterar o Supabase.

## Decisão sobre o hash encadeado

**Decisão (provisória): não se implementa o hash encadeado do regime anterior.** Implementa-se só o código hash impresso.

O que se encontrou:

- O art. 10.º do Regime Jurídico das Facturas (Decreto Presidencial 71/25) exige, na factura, o código hash, a identificação do programa validado e o número de certificação. Isto faz-se: o documento impresso mostra 4 caracteres da assinatura.
- O regime anterior da AGT/Ministério das Finanças (SAF-T AO) definia uma assinatura RSA-SHA1 **encadeada** (data, data de registo, número, total e hash do documento anterior da mesma série), assinada com a **chave privada do produtor**, com 4 caracteres impressos.
- A especificação actual (Decreto Executivo 683/25, anexos da API JSON) descreve três assinaturas JWS e não inclui o documento anterior em nenhuma delas. Não consegui ler o texto do decreto, só descrições de terceiros, por isso não sei se o "código hash" é a própria assinatura JWS ou outra coisa.

Porque não se encadeia agora:

1. Este programa nunca contém a chave privada do produtor (decisão de segurança, ver "Assinaturas"). Um encadeamento assinado com essa chave não se pode fazer aqui.
2. Se a AGT quiser o encadeamento só no SAF-T ou só do lado dela, fazê-lo no programa seria trabalho perdido.
3. Ainda não há documentos com valor fiscal (todas as folhas dizem "sem valor fiscal" até haver número de certificação), por isso decidir mais tarde não deixa documentos a corrigir.

**Perguntas a fazer à AGT** (Portal do Parceiro / homologação), antes de entregar a AGT (o envio do passo 9 e o SAF-T do passo 10 já usam convenções provisórias, ver acima):

1. O "código hash" do documento impresso é um extracto da `jwsDocumentSignature`? Quais as posições dos caracteres?
2. Há encadeamento (assinatura do documento anterior da mesma série) no SAF-T (AO), e quem o calcula?
3. O que vai no campo `Hash` e `HashControl` do SAF-T (AO) para facturas emitidas por esta via?

Se a resposta exigir encadeamento calculado pelo programa, acrescenta-se então um campo com a assinatura anterior na tabela `documento` (migração nova), que só vale para os documentos emitidos a partir daí.

## Dados fixos do produtor

Preencher `ferramentas/definir-dominio.mjs` antes de compilar (nome e NIF do produtor, endereço e chave pública do Supabase). O que estiver preenchido não aparece ao cliente. O endereço da AGT segue o ambiente escolhido e as séries à mão ficam em "Avançado".

## Decisões provisórias (a confirmar com a especificação da AGT)

- NIF: 9 a 14 letras ou algarismos.
- IVA: taxa livre (0 a 100%); com 0% é obrigatório o motivo de isenção. As taxas e os códigos oficiais substituirão isto.
- Arredondamento do IVA: por linha, ao cêntimo mais próximo.
- Séries: registadas à mão, tal como a AGT as atribuir.
- Valores guardados em cêntimos (números inteiros), preços sem IVA.
- Clientes e artigos não se apagam, desactivam-se.

## Ver o layout no navegador

Abrir `src/index.html`. No navegador não há base de dados: aparece o botão "Ver só o layout".

## Obter o instalador (Windows)

1. No GitHub: separador **Actions** > **Compilar DH s.fact** > execução mais recente.
2. Em **Artifacts**, descarregar `fiskora-instalador-windows`.
3. Descompactar e executar o instalador `.exe`.

## Reprodutibilidade

As versões das dependências ficam fixadas no repositório em `package-lock.json` (raiz) e `src-tauri/Cargo.lock`.

1. Primeira vez: no GitHub, **Actions > Fixar versões > Run workflow**. Cria os dois ficheiros e guarda-os no ramo `main` (se o ramo tiver protecção contra envios directos, o passo final falha: nesse caso descarregue-os do artefacto `ficheiros-de-bloqueio` de uma compilação e junte-os à mão).
2. Depois disso, `Compilar DH s.fact` usa `npm ci` (versões exactas) e o Cargo respeita o `Cargo.lock`. Sem os ficheiros, a compilação avisa mas continua.
3. `Publicar versão` **exige** os dois ficheiros e falha se faltarem.
4. Para actualizar dependências de propósito: `npm update` e `cargo update --manifest-path src-tauri/Cargo.toml` num computador, testar e enviar os ficheiros alterados.

## Estrutura

- `src/`: interface (HTML, CSS, JS). `js/dados.js` liga a interface aos comandos em Rust.
- `src-tauri/src/db.rs`: base de dados cifrada e migrações.
- `src-tauri/src/cmds.rs`: comandos e validações.
- `src-tauri/src/assinatura.rs`: JSON canónico e assinaturas JWS RS256.
- `src-tauri/src/copias.rs`: cópias de segurança com senha, restauro e cópia automática diária.
- `src-tauri/src/actualizacao.rs`: procura e instalação de actualizações assinadas.
- `src-tauri/src/agt.rs`: envio à AGT (fila, pedidos, respostas). `src-tauri/src/saft.rs`: ficheiro SAF-T (AO). `src-tauri/src/relatorios.rs`: consultas dos relatórios. `src/js/relatorios.js`: ecrã de relatórios, CSV e diálogo do SAF-T. `src/js/agt.js`: fila de envio, ligação à AGT e envio automático.
- `ferramentas/`: chaves do produtor, assinatura do software e preparação das actualizações (Node.js).
- `.github/workflows/build.yml`: compilação e testes automáticos no GitHub.

Nunca guardar chaves de assinatura, certificados ou palavras-passe neste repositório.

## Para comercializar (a ter presente)

- Cada instalação tem a sua base de dados cifrada e a sua chave: os dados de clientes diferentes nunca se misturam.
- A chave privada do produtor nunca vai no programa nem no repositório.
- Licenças de terceiros: Tauri (e o plugin de janelas tauri-plugin-dialog), rusqlite, RustCrypto (rsa, sha2, argon2), SQLCipher e OpenSSL têm licenças que permitem uso comercial, mas exigem manter os avisos de direitos de autor. Antes de vender, gerar a lista oficial das dependências (por exemplo com `cargo about` ou `cargo license`) e incluí-la no instalador.
- Assinar o instalador do Windows com um certificado de assinatura de código; sem isso o Windows avisa o cliente de que o editor é desconhecido.
- Falta decidir e escrever: termos de licença de utilização, política de privacidade e o modelo de licenciamento (por empresa, por estabelecimento ou por ano) com a respectiva activação.
- As cópias de segurança e as actualizações assinadas estão feitas (passo 11); a validação pela AGT é o passo 12. A preparação (perguntas à AGT, lista de verificação e casos de teste) está em `docs/homologacao.md`.

## Acesso online no programa (passo 11.1, feito, por testar)

Definições > Acesso online: endereço, chave pública e chave da empresa; o botão «Enviar agora» envia documentos, recibos e artigos. O envio é manual.

## Página web (passo 11.2, feito, por testar)

Pasta `web/`: preencher `config.js` com o endereço e a chave pública e publicar a pasta num alojamento estático com HTTPS. Mostra as empresas do utilizador, a última actualização, as vendas dos últimos 30 dias, os valores por receber e o stock em falta (11.3, feito, por testar).

## Antes de vender (revisão por leitura do código; nada compilado nem testado contra ataques)

1. [x] Número de certificação: já não se escreve à mão; só conta o que vem no instalador (por testar).
2. [ ] Actualizações: substituir a chave pública de exemplo em `tauri.conf.json` (`ferramentas/LEIA-ME.md`).
3. [ ] Senha da API da AGT: um utilizador técnico pode conseguir extraí-la do PC do cliente. Se for a do produtor, enviar através de um servidor próprio.
4. [ ] Documentos rejeitados: botão de correcção, sem contar a venda duas vezes.
5. [ ] Licença ou activação: hoje o instalador pode ser instalado em qualquer número de PCs.
6. [ ] O bloqueio após 5 senhas erradas perde-se ao reiniciar o programa.

## Planos e activação (7 passos)

O cliente escolhe o plano (anual ou 6 meses), faz a transferência e envia o NIF com a referência. O produtor confirma no banco e concede o plano.

1. Domínio em `ferramentas/definir-dominio.mjs` (**feito**).
2. Ecrã Planos dentro do programa (**feito, por testar**).
3. Base de dados (**feito, por testar**): `supabase/migrations/0006_planos.sql`.
4. Página `/planos` no site (**feito, por testar**): `web/planos/`. Os dados do banco vêm do ficheiro `.mjs`.
5. Página administrativa (**feito, por testar**): `site-produtor/`, para publicar num site à parte. Entra-se com a conta do produtor.
6. Activação no programa (**feito, por testar**): correr `0007_estado_licenca.sql`; o ecrã Planos mostra o plano em vigor pelo NIF.
7. Validade, avisos e uso sem internet.
   - Guardar a activação no computador, por NIF (**feito, por testar**).
   - Aviso no Painel 30 dias antes do fim, só ao administrador (**feito, por testar**).
   - Sem plano pago fica no **plano grátis**: continua a trabalhar e a facturar.
   - Limites do plano grátis:
     - Exportar para Excel (**feito, por testar**; o CSV continua livre).
     - Consulta online no telemóvel (**feito, por testar**): correr `0008_limite_consulta.sql` e publicar `web/` de novo. O limite está no servidor.
     - Número de utilizadores (**feito, por testar**): definir `limiteUtilizadoresGratis` no `.mjs`. Quem já existe continua activo.
   - Limites de Excel e utilizadores verificados também no Rust (**feito, por testar**).

Para instalar o passo 3, no SQL Editor do Supabase:

1. Correr `0006_planos.sql` uma vez.
2. Criar a conta do produtor em Authentication > Users e correr, trocando o email:
   `insert into public.produtor select id from auth.users where email = 'produtor@exemplo.com';`
3. Definir os preços (em cêntimos): `update public.plano set preco_cent = 0000 where codigo = 'anual';` e o mesmo para `semestral`, trocando `0000` pelo valor.

## Fluxo dos planos

- **No programa:** o cliente só vê a página de compra (`/planos`, no domínio do produtor), embutida no ecrã Planos. Escolhe o plano, transfere e envia o NIF com a referência.
- **Fora do programa, noutro site (`site-produtor/`):** o produtor confirma as vendas, consulta o NIF e concede o plano.
- **Activação:** fica ligada ao NIF no servidor e guardada no computador do cliente.
- **Gerente da empresa:** consulta os dados da empresa online, no telemóvel.

## Dados a preencher (um só ficheiro)

Em `ferramentas/definir-dominio.mjs`: domínio, endereço e chave pública do Supabase, nome e NIF do produtor, titular, banco, IBAN e os dois preços. A compilação no GitHub gera os ficheiros do programa e dos sites (descarregar o artefacto `sites`) e `supabase/precos.sql`, que se corre no SQL Editor.

**O que cada um vê:** o administrador da loja vê só o que lhe é permitido e o programa não mostra o domínio; o produtor vê tudo na sua página, fora do programa.

## Esconder o domínio (feito, por testar)

- O programa não mostra o endereço em nenhum texto.
- O site só aparece depois de abrir bem, para a página de erro (que mostra o endereço) nunca se ver.
- Botão direito bloqueado no ecrã Planos e na página `/planos`.

**Limite:** isto esconde o domínio do utilizador comum. Um técnico consegue descobri-lo pelo tráfego da rede ou examinando o programa. A segurança tem de estar no servidor (permissões no Supabase), não no segredo do endereço. Se o repositório no GitHub for público, o domínio escrito no `.mjs` fica à vista de todos.

## Revisão dos planos (antes de compilar)

Verificado: sintaxe dos ficheiros JavaScript e nomes repetidos entre os ficheiros do programa. **Não verificado:** compilação, SQL e funcionamento com o Supabase.

Ordem no Supabase: `0006`, `0007`, `0008`, `supabase/precos.sql` e a conta de produtor.

Atenção:
- O domínio no `.mjs` tem de ser o endereço final. Se o site redireccionar (por exemplo para `www.`), o ecrã Planos não aparece.
- Qualquer pessoa pode enviar pedidos pela página `/planos`; conceder só depois de ver o dinheiro no banco.
- Os limites de Excel e de utilizadores são também verificados no Rust (`licenca.rs`), com a licença na base de dados cifrada e protecção contra atrasar o relógio (**por compilar e testar**). O CSV continua livre.

## Revisão de segurança e lógica (27/12/2026)

Revisão parcial do código, por leitura. Não é uma auditoria: nada foi executado, e não foram revistos um a um a interface, a página web de consulta, o SAF-T, os cálculos de IVA nem a assinatura.

### Feito nesta fase, por compilar e testar
Bloqueio de senha persistente; termos e privacidade (rascunhos); licenças de terceiros; anular planos e avisos; envio automático; correcção de rejeitados (incompleta); limite de computadores (grátis 1, 6 meses 6, anual 10).

### O que já está bem
- Base de dados cifrada (SQLCipher), chave no cofre do Windows; senhas com Argon2.
- Documentos e recibos não se alteram nem apagam (triggers); número único por série; datas não recuam.
- Permissões verificadas no Rust; emparelhamento do telemóvel com TLS e código aleatório.

### Crítico (antes de vender)
1. Compilar e passar todos os testes. O instalador só deve ser distribuído se os testes passarem.
2. Um documento rejeitado e depois corrigido: já não conta duas vezes nas vendas, dívida, stock, caixa e dados online; no SAF-T o original vai como anulado (`A`). **Por compilar e testar.** Por resolver: recibos já emitidos sobre o original. Confirmar o SAF-T com a AGT.
3. Restaurar uma cópia antiga faz a numeração voltar atrás e pode repetir números já entregues. Ao restaurar: avisar e obrigar a usar séries novas.
4. Vários computadores com o mesmo NIF precisam de séries próprias; o programa ainda não o garante.
5. O servidor devolve o número de activação a quem souber o NIF, e qualquer pessoa pode ocupar os lugares. Usar um código secreto de activação.
6. Não há registo de auditoria (quem anulou, alterou preços, restaurou, mudou senhas).

### Importante
- Licença assinada pelo servidor, com validade offline de 30 a 60 dias.
- Um relógio adiantado permite emitir com data errada e bloqueia a série até essa data: guardar a última data vista e avisar.
- O bloqueio de senha é geral: passar a ser por utilizador, com espera crescente.
- Autenticação de dois factores no Supabase e no GitHub, e na conta de produtor.
- Envio online só das alterações, com limite de tamanho no servidor.
- Cópias de segurança também fora do computador, e testar o restauro.

### Fora do código
Homologação AGT, revisão dos termos por um jurista, certificado de assinatura do Windows, chaves de actualização guardadas em local seguro.

### Passos que faltam
| Passo | Conteúdo |
|---|---|
| 8 | Compilar, testar e corrigir os passos 1 a 7 |
| 9 | Séries por computador e protecção no restauro (feito, por testar) |
| 10 | Rejeitados sem contagem dupla (depende da AGT) |
| 11 | Código secreto de activação (feito, por testar) |
| 12 | Licença assinada offline (30 dias) e troca de computadores (feito, por testar) |
| 13 | Registo de auditoria (feito, por testar) |
| 14 | Contas, bloqueio e relógio |
| 15 | Envio online só das alterações |

## Notas de crédito

- O desconto da factura passa a aparecer na nota de crédito (impressão, SAF-T e AGT). **Por compilar e testar.**

## Linhas a 0 Kz

- Só o administrador pode emitir um documento com um artigo de preço 0. **Por compilar e testar.** A confirmar na homologação se a AGT aceita.

## Caixa

- Pagar uma conta a fornecedor em numerário regista a saída na caixa de quem paga. **Por compilar e testar.**
- SAF-T: os recibos passam a incluir a retenção na fonte (como II, Imposto Industrial) e o IVA cativo. **Por compilar e validar.** No envio electrónico à AGT, o recibo (RG) passa a levar `withholdingTaxList` (**por confirmar na homologação**).
- A devolução em numerário sai da caixa de quem emite a nota de crédito (antes: de quem vendeu). **Por compilar e testar.**
