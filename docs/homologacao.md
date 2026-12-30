# Dossier de homologação (passo 12)

Preparação da validação do DH s.fact pela AGT. Este documento não substitui a especificação nem os
anexos da AGT: reúne o que o programa já faz, o que ficou por confirmar, e os testes a correr e a
registar antes de submeter.

## 1. O que depende de quem

| Parte | Quem | Quando |
|---|---|---|
| Responder às perguntas da secção 3 | AGT (Portal do Parceiro / homologação) | Já; as perguntas 24 a 33 decidem se a estrutura do envio está certa |
| Envio à AGT pela API (passo 9) | Programação | Feito segundo a documentação oficial; falta testar na homologação |
| Testes internos da secção 5 | Quem produz o programa, num Windows real | Depois de a compilação no GitHub passar |
| Validar o SAF-T contra o XSD oficial | Quem produz o programa, com o XSD da AGT | Quando a AGT o fornecer |
| Atribuição do número de certificação | AGT | Só no fim |

O passo 9 está feito segundo a documentação oficial da AGT, mas só a homologação confirma o que a
documentação não mostra por completo (perguntas 24 a 32).
Os casos 22 a 28 da secção 5 testam-se agora, no ambiente de homologação da AGT, e são eles que dizem
se a estrutura está certa.

## 2. O que o programa já faz

| Área | Estado | Onde |
|---|---|---|
| Documentos FT, FR, FA e NC; numeração por série; imutáveis (gatilhos); anulação por NC total; NC parcial | Feito | `documentos.rs`, `db.rs` |
| Recibos RG, parciais ou totais, imutáveis | Feito (tipo RG por confirmar) | `recibos.rs` |
| Assinatura JWS RS256 em cada documento; chave do contribuinte cifrada, nunca devolvida à interface | Feito (cabeçalho e `documentTotals` por confirmar) | `assinatura.rs`, `cmds.rs` |
| Impressão A4 e PDF, QR, faixa "sem valor fiscal" sem número de certificação, código hash impresso | Feito (convenções por confirmar) | `impressao.rs`, `index.html` |
| Contratos e facturação recorrente | Feito | `contratos.rs` |
| Cópias de segurança, restauro, cópia diária; actualizações assinadas | Feito (actualizações por configurar) | `copias.rs`, `actualizacao.rs` |
| SAF-T (AO) e relatórios | Feito (sem validação do XSD) | `saft.rs`, `relatorios.rs` |
| Envio à AGT, fila, reenvio, estados e pedido de séries | Feito segundo a documentação oficial; não testado contra a AGT | `agt.rs`, `agt.js` |

## 3. Perguntas à AGT (por responder)

Estas dúvidas já estão no README, por ordem de impacto. Cada resposta deve ser registada na secção 7.

**Assinaturas e hash**
1. O "código hash" impresso no documento é um extracto da `jwsDocumentSignature`? Que posições?
2. Há encadeamento (assinatura do documento anterior da mesma série) no SAF-T (AO), e quem o calcula?
3. O que vai nos campos `Hash` e `HashControl` do SAF-T (AO) para facturas emitidas por esta via?
4. Cabeçalho JWS: os exemplos oficiais usam `{"typ":"JOSE","alg":"RS256"}` e é o que se usa. Confirmar para a assinatura dos documentos.
5. O `documentTotals` entra na assinatura do documento? O texto manda; o exemplo não inclui.
6. O campo `jwsDocumentSignature` aparece com tamanho fixo 256, o que não cabe num JWS completo: refere-se à assinatura em bruto?
7. Formato dos números nos totais assinados: `385000.5` ou `385000.50`?
8. `companyName` na assinatura do documento: nome do cliente (como no exemplo) ou do contribuinte (como diz o texto)?

**Documentos**
9. Tabelas oficiais: códigos de isenção, tipos de taxa (NOR, INT, RED, ISE, OUT) e tipos de operação (SG, TB).
10. Arredondamento do IVA: sobre o valor da linha já truncado, por linha, como está?
11. Séries: como se pedem e registam? O número de documento tem de ter pelo menos 8 caracteres.
12. Consumidor final: NIF 999999999 e país AO são aceites como no DH s.fact?

**Recibos**
13. Tipo de documento: RG, RC (numerário) ou AR (aviso de cobrança)?
14. `documentTotals` dos recibos: imposto 0 e o valor recebido como total, como está?
15. Estrutura completa do objecto `paymentReceipt` e códigos das formas de pagamento.
16. Estorno de recibos: como se comunica à AGT um recibo estornado, antes e depois do envio? O programa estorna, mas envia `documentStatus` A (antes do envio) ou só assinala no ecrã (depois).

**Impressão**
17. QR: a especificação pede a versão 4 (33x33), mas o URL não cabe com correcção M; o DH s.fact usa a menor versão em que cabe. Serve?
18. O QR é aceite em vector em vez de PNG 350x350? O logótipo da AGT sobre o QR é obrigatório?
19. É obrigatória a marcação "Original" / "Duplicado"?

**SAF-T (AO)**
20. XSD oficial: espaço de nomes, versão `1.01_01`, ordem e obrigatoriedade dos elementos.
21. `CompanyID`, `City`, `TaxEntity`, `AccountID` e identificador do cliente (`CF` para consumidor final).
22. Códigos de `PaymentMechanism` (o DH s.fact usa NU, TB, MB, CH, OU).
23. Estado `N` para facturas anuladas por NC, e `Payment` nas facturas-recibo.

**Respondidas pela documentação oficial da AGT** (já aplicadas no programa; confirmar na homologação):
- Endereços, autenticação e serviços: homologação `https://sifphml.minfin.gov.ao/sigt/fe/v1`, produção `https://sifp.minfin.gov.ao/sigt/fe/v1`; autenticação Basic; `registarFactura`, `obterEstado`, `solicitarSerie`.
- O pedido de registo não leva `jwsSignature` próprio; cada documento leva a sua `jwsDocumentSignature` e o software a `jwsSoftwareSignature`. O `softwareInfoDetail` tem só `productId`, `productVersion` e `softwareValidationNumber`.
- Cabeçalho JWS dos exemplos: `{"typ":"JOSE","alg":"RS256"}`.
- Tipos de documento: o recibo RG ("Outros Recibos Emitidos") existe; `operationType` por linha com os 12 valores que o DH s.fact já usa; recibos sem `lines`, com `paymentReceipt`.
- Respostas: `requestID`, `errorList` com `idError` e `descriptionError`, `resultCode` 0, 1, 2, 7, 8 e 9, e V ou I por documento; E09 e `successRequestID`.
- Pedido e resposta das séries (`seriesFEResult` com `seriesCode`, `firstDocumentNo`, `lastDocumentNo`); máximo de 30 documentos por pedido; penalização por envio com mais de 24 horas.

**Ainda por confirmar com a AGT (envio e séries)**
24. Credenciais: o produtor pede-as por email a produtores.dfe.dcrr.agt@minfin.gov.ao. Foram pedidas? Servem para homologação e produção?
25. `referenceInfo` das notas de crédito: é por linha, com `reference` e `reason`?
26. Recibos (RG): estrutura exacta de `paymentReceipt.sourceDocuments` (`lineNo`, `sourceDocumentID`, `OriginatingON`, `documentDate`, `creditAmount`) e se o tipo certo para um recibo é RG, RC ou AR.
27. Campos exigidos nas linhas além dos que a documentação mostra (`taxPointDate`, `unitPriceBase`); a isenção só com `taxExemptionCode`.
28. `seriesYear` número ou texto, e `establishmentNumber`: o que é e como se obtém para cada estabelecimento?
29. Série de contingência (emissão sem ligação): como pedir e quando usar? O DH s.fact só pede séries do regime normal e, no modo de contingência, usa essas mesmas séries, sem campo próprio no envio (`seriesContingencyIndicator` = "N"). Está correcto?
30. Documento rejeitado: confirmar o fluxo de correcção (`documentStatus` C com `rejectedDocumentNo`), feito para facturas e por testar.
31. Versão do esquema (`2.0` ou `1.2`) e o endereço de registo (`/sigt/fe/v1/` ou `/sigt/fe/ws/v1/`).
32. Validar as séries já registadas à mão: a AGT só aceita séries que ela própria atribuiu? Como se sincronizam as séries existentes? O DH s.fact consulta-as (`listarSeries`), mas não as regista. O que assina o `jwsSignature` deste pedido?

## 4. Antes de submeter (lista de verificação)

- [ ] Envio testado contra o ambiente de homologação da AGT (casos 22 a 28), e o que a AGT corrigir aplicado em `agt.rs`.
- [ ] A compilação do GitHub passa, incluindo os testes (`cargo test`).
- [ ] `package-lock.json` e `src-tauri/Cargo.lock` no repositório (correr "Fixar versões").
- [ ] Chave de actualização configurada (`pubkey` real e segredos no GitHub) e uma actualização testada de ponta a ponta.
- [ ] Chave de assinatura do contribuinte importada na instalação de teste; chave do produtor gerada com `ferramentas/` e guardada fora do repositório.
- [ ] Séries reais atribuídas pela AGT, registadas em Definições.
- [ ] Nome e NIF do produtor preenchidos em Definições.
- [ ] SAF-T validado contra o XSD oficial, sem erros.
- [ ] Respostas às perguntas da secção 3 aplicadas, e as constantes provisórias corrigidas (`saft.rs`, `assinatura.rs`, `impressao.rs`).
- [ ] Instalador assinado com certificado de assinatura de código.
- [ ] Todos os testes da secção 5 feitos, com o resultado e a evidência registados.

## 5. Testes a correr num Windows real

Testes internos, escritos a partir do que o DH s.fact faz. A AGT pode pedir outros. Registe o resultado
(passou / falhou), a data, a versão do programa e a evidência (captura de ecrã ou ficheiro).

| N.º | Caso | Resultado esperado |
|---|---|---|
| 1 | Instalar num Windows limpo e fazer a configuração inicial | Abre sem erro; base cifrada criada |
| 2 | Tentar emitir sem chave de assinatura importada | Recusa, com mensagem a pedir a chave |
| 3 | Importar a chave e usar "Testar assinatura" | Assinatura de teste criada e verificada |
| 4 | Emitir FT com artigo a 14% e artigo isento | Totais correctos; isenção com código; documento assinado |
| 5 | Emitir FR e FA | Numeração sequencial na série certa |
| 6 | Emitir FT com data futura, inválida ou anterior à última da série | Recusa em todos os casos |
| 7 | Anular uma FT com NC | NC com as mesmas linhas, referência e motivo; segunda anulação recusada |
| 8 | Tentar anular um documento com recibo; estornar o recibo e tentar de novo | Recusa antes do estorno; aceita depois |
| 9 | Emitir recibo parcial e depois o resto | Estado Parcial e depois Pago; acima do valor em aberto é recusado |
| 10 | Um recibo para várias facturas | Itens e total correctos |
| 11 | Imprimir e "Guardar como PDF" uma FT, uma NC e um recibo | Folha A4 completa; QR; faixa "sem valor fiscal" sem certificação |
| 12 | Ler o QR com um telemóvel | O URL tem o NIF e o número do documento com `%20` |
| 13 | Preencher o número de certificação | A faixa desaparece; o número aparece nos documentos |
| 14 | Contrato mensal: emitir períodos, tentar repetir o mesmo período | Facturas preparadas; repetição bloqueada |
| 15 | Tentar alterar ou apagar um documento emitido na base de dados | Recusado pelos gatilhos |
| 16 | Exportar SAF-T de um mês e do ano inteiro | Ficheiro `.xml` gravado; avisos mostrados |
| 17 | Validar o `.xml` com o XSD oficial | Sem erros (depende de ter o XSD) |
| 18 | Conferir totais do SAF-T com o relatório de IVA do mesmo período | Incidência e IVA iguais |
| 19 | Exportar cada relatório em CSV e abrir no Excel | Acentos correctos; números como números |
| 20 | Fazer cópia de segurança, restaurar noutro utilizador ou computador | Dados e numeração iguais aos da cópia |
| 21 | Instalar uma actualização assinada | Cópia automática antes de migrar; programa reabre |
| 22 | Configurar a ligação (homologação) e enviar uma FT, uma NC e um recibo | Ficam Enviado e depois Validado; se a AGT recusar, o motivo aparece na fila |
| 23 | Enviar sem ligação à internet e depois com ligação | Fica Por enviar com a mensagem de erro; segue no envio seguinte, pela ordem de emissão |
| 24 | Documento rejeitado pela AGT (por exemplo, NIF inválido) | Fica Rejeitado com o motivo; "Tentar de novo" volta a pô-lo na fila |
| 25 | Importar a assinatura do software de outra versão | Recusa, a indicar a versão certa |
| 26 | Guardar o ambiente de produção | Pede confirmação |
| 27 | Pedir uma série FT, NC e RG à AGT | A AGT devolve o código; a série aparece em Definições e já se emite com ela |
| 28 | Emitir um documento com mais de 24 horas sem envio | O painel avisa; envia-se e fica Validado (a AGT pode marcar penalização) |
| 29 | Definições > Séries > "Ver séries na AGT" | A lista mostra as séries atribuídas pela AGT |

## 6. Evidências a guardar

- Uma pasta por versão testada, com o número da versão e a data.
- Para cada caso da secção 5: captura de ecrã, PDF ou ficheiro gerado.
- O SAF-T exportado e o resultado da validação do XSD.
- O texto de cada resposta da AGT, com a data.
- A versão do Windows e do WebView2 usados nos testes.

- Depois da certificação, que alterações ao programa obrigam a certificar de novo?
- Um documento rejeitado e corrigido (`documentStatus` C): o original deixa de contar nas vendas, no stock e no SAF-T?

## 7. Registo das respostas da AGT

| Pergunta | Data da pergunta | Resposta | O que se alterou no programa |
|---|---|---|---|
| | | | |

## 8. Dúvidas novas (revisão da documentação, 30/12/2026)

33. `solicitarSerie`: o `jwsSignature` assina 5 campos (bloco de exemplo) ou 4 (tabela, o que o programa usa)?
34. `softwareInfoDetail.signatureVersion` aparece como obrigatório na tabela de "Registar Factura", mas em nenhum exemplo. É para enviar? Entra na assinatura?
35. `documentStatus` só admite N e C: como se envia um recibo estornado antes do envio? O programa envia N e avisa no ecrã.
36. `listarSeries`: `establishmentNumber` é mesmo obrigatório? O programa não o envia.
