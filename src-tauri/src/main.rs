// Evita abrir a janela de consola no Windows na versão final.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actualizacao;
mod agt;
mod agt_consultas;
mod retencao;
mod armazens;
mod contingencia;
mod assinatura;
mod caixa;
mod cmds;
mod contas;
mod contratos;
mod copias;
mod copias_diarias;
mod integridade;
mod db;
mod emparelhar;
mod whatsapp;
mod documentos;
mod emissao;
mod impressao;
mod licenca;
mod modo;
mod lucro;
mod marca;
mod online;
mod recibos;
mod relatorios;
mod saft;
mod sistema;
mod validades;

use std::sync::Mutex;
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            // A base de dados cifrada fica na pasta de dados da aplicação do utilizador.
            let estado = match app.path().app_data_dir() {
                Ok(dir) => {
                    let aberta = std::fs::create_dir_all(&dir)
                        .map_err(|e| e.to_string())
                        .and_then(|_| {
                            modo::carregar(&dir);
                            // Cópia automática do dia, antes de abrir a base e de lhe aplicar migrações.
                            // Se falhar, não impede o arranque.
                            // Se acabou de instalar uma actualização, faz-se uma cópia própria mesmo que já
                            // exista a do dia, porque a base vai ser migrada pela versão nova.
                            let marcador = dir.join(actualizacao::MARCADOR_COPIA);
                            let etiqueta = if marcador.exists() {
                                format!("{}-actualizacao", copias::data_hoje())
                            } else {
                                copias::data_hoje()
                            };
                            if !dir.join(integridade::MARCADOR).exists() && copias::copia_automatica(
                                &modo::base_de_dados(&dir),
                                &modo::pasta_copias(&dir),
                                &etiqueta,
                                7,
                            )
                            .is_ok()
                            {
                                let _ = std::fs::remove_file(&marcador);
                            }
                            db::abrir(&modo::base_de_dados(&dir)).map(|(conn, cifra)| {
                                integridade::verificar(&conn, &dir);
                                (conn, cifra)
                            })
                        });
                    match aberta {
                        Ok((conn, cifra)) => db::Estado::com_bd(conn, cifra),
                        Err(e) => db::Estado::com_erro(e),
                    }
                }
                Err(e) => db::Estado::com_erro(e.to_string()),
            };
            app.manage(Mutex::new(estado));
            copias_diarias::iniciar(app.handle().clone());
            emparelhar::iniciar_recepcao(app.handle().clone());
            online::iniciar_envio_automatico(app.handle().clone());
            licenca::iniciar_verificacao(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cmds::versao,
            licenca::plano_pago,
            licenca::activar_codigo,
            licenca::substituir_computador,
            online::estado_online,
            online::guardar_online,
            online::sincronizar_online,
            cmds::estado_app,
            modo::modo_experiencia,
            modo::mudar_modo,
            cmds::configurar_inicial,
            cmds::entrar,
            sistema::estado_sistema,
            sistema::definir_sistema,
            sistema::obter_dispositivo,
            sistema::guardar_dispositivo,
            validades::listar_validades,
            armazens::listar_armazens,
            armazens::criar_armazem,
            armazens::transferir_stock,
            contingencia::estado_contingencia,
            contingencia::definir_contingencia,
            validades::juntar_validade,
            validades::remover_validade,
            emparelhar::criar_convite,
            emparelhar::convite_texto,
            emparelhar::ligar_principal,
            emparelhar::artigos_principal,
            emparelhar::venda_principal,
            emparelhar::codigos_lidos,
            emparelhar::cancelar_convite,
            emparelhar::listar_aparelhos,
            emparelhar::bloquear_aparelho,
            cmds::sair,
            cmds::aviso_relogio,
            cmds::listar_auditoria,
            cmds::listar_fornecedores,
            cmds::guardar_fornecedor,
            cmds::alterar_estado_fornecedor,
            cmds::listar_compras,
            cmds::registar_compra,
            cmds::anular_compra,
            whatsapp::abrir_whatsapp,
            sistema::abrir_manual,
            caixa::listar_caixa,
            caixa::registar_caixa,
            caixa::fechar_caixa,
            caixa::listar_fechos,
            contas::listar_contas,
            contas::registar_conta,
            contas::pagar_conta,
            lucro::relatorio_lucro,
            cmds::listar_utilizadores,
            cmds::criar_utilizador,
            cmds::alterar_estado_utilizador,
            cmds::redefinir_senha,
            cmds::obter_empresa,
            cmds::guardar_empresa,
            cmds::listar_estabelecimentos,
            cmds::criar_estabelecimento,
            cmds::listar_series,
            cmds::registar_serie,
            cmds::listar_clientes,
            cmds::guardar_cliente,
            cmds::alterar_estado_cliente,
            cmds::listar_artigos,
            cmds::guardar_artigo,
            cmds::alterar_estado_artigo,
            cmds::estado_chave,
            cmds::importar_chave,
            cmds::testar_assinatura,
            cmds::obter_chave_publica,
            cmds::emitir_documento,
            cmds::anular_documento,
            cmds::listar_documentos,
            cmds::obter_documento,
            integridade::estado_integridade,
            copias_diarias::estado_copia_externa,
            copias_diarias::escolher_pasta_copia,
            copias_diarias::guardar_copia_externa,
            cmds::obter_conhecimento,
            cmds::registar_conhecimento,
            cmds::listar_em_aberto,
            cmds::emitir_recibo,
            cmds::estornar_recibo,
            cmds::listar_recibos,
            cmds::obter_recibo,
            cmds::listar_contratos,
            cmds::obter_contrato,
            cmds::guardar_contrato,
            cmds::alterar_estado_contrato,
            cmds::listar_a_facturar,
            cmds::emitir_periodo,
            cmds::folha_documento,
            cmds::folha_recibo,
            cmds::registar_impressao,
            cmds::obter_certificado,
            cmds::estado_copia,
            cmds::escolher_destino_copia,
            cmds::escolher_ficheiro_copia,
            cmds::criar_copia_seguranca,
            cmds::ver_copia,
            cmds::restaurar_copia,
            cmds::escolher_destino_ficheiro,
            cmds::exportar_saft,
            cmds::gravar_csv,
            cmds::gravar_xlsx,
            cmds::obter_produtor,
            cmds::guardar_produtor,
            cmds::relatorio_iva,
            cmds::relatorio_clientes,
            cmds::relatorio_artigos,
            cmds::relatorio_por_receber,
            cmds::relatorio_recebimentos,
            cmds::estado_agt,
            cmds::guardar_ligacao_agt,
            cmds::importar_software_agt,
            cmds::listar_envios,
            cmds::tentar_de_novo,
            cmds::enviar_pendentes,
            cmds::actualizar_estados,
            cmds::solicitar_serie_agt,
            cmds::listar_series_agt,
            agt_consultas::consultar_factura_agt,
            agt_consultas::validar_documento_agt,
            cmds::obter_logo,
            licenca::estado_suspensao,
            cmds::guardar_logo,
            actualizacao::procurar_actualizacao,
            actualizacao::instalar_actualizacao,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o DH s.fact");
}
