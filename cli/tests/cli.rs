use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_motor-gestion"))
        .args(args)
        .output()
        .expect("la CLI debe ejecutarse")
}

fn output_text(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout debe ser UTF-8")
}

#[test]
fn horno_sin_corte_consume_veinte_litros() {
    let result = run(&["horno"]);
    assert!(result.status.success());
    let json = output_text(&result);
    assert!(json.starts_with('{') && json.trim_end().ends_with('}'));
    assert!(json.contains("\"escenario\":\"horno\""));
    assert!(json.contains("\"agua\":80"));
    assert!(json.contains("\"tiempo\":10"));
    assert!(json.contains("\"consumido\""));
    assert!(json.contains("\"progreso\""));
}

#[test]
fn horno_con_corte_o_presion_baja_explica_el_bloqueo() {
    let corte = run(&["horno", "--corte", "4"]);
    assert!(corte.status.success());
    let json = output_text(&corte);
    assert!(json.contains("\"agua\":92"));
    assert!(json.contains("\"bloqueo\":\""));
    assert!(json.contains("electric"));

    let presion = run(&["horno", "--presion", "2"]);
    assert!(presion.status.success());
    let json = output_text(&presion);
    assert!(json.contains("\"agua\":100"));
    assert!(json.contains("pressure"));
}

#[test]
fn dos_consumidores_reasignan_agua_y_panaderias_priorizan_espera() {
    let dos = run(&["dos-consumidores"]);
    assert!(dos.status.success());
    let json = output_text(&dos);
    assert!(json.contains("\"agua\":0"));
    assert!(json.contains("\"proceso\":\"segundo\""));
    assert!(json.contains("electric"));

    let pan = run(&["panaderias"]);
    assert!(pan.status.success());
    let json = output_text(&pan);
    assert!(json.contains("\"sacos\":2"));
    assert!(json.contains("\"proceso\":\"antigua\""));
}

#[test]
fn plantas_comparten_proporcionalmente() {
    let result = run(&["plantas"]);
    assert!(result.status.success());
    let json = output_text(&result);
    assert!(json.contains("\"agua\":0"));
    assert!(json.contains("\"agua\":4"));
    assert!(json.contains("\"agua\":8"));
}

#[test]
fn argumentos_invalidos_dan_error_y_ayuda_espanola() {
    let bad = run(&["horno", "--corte", "x"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("corte"));
    let help = run(&["--help"]);
    assert!(help.status.success());
    assert!(output_text(&help).contains("Escenarios"));
}

#[test]
fn cadena_y_resumen_exponen_produccion_y_unidades() {
    let report = run(&["cadena", "--resumen"]);
    assert!(report.status.success());
    let json = output_text(&report);
    assert!(json.contains("\"piezas\":3"));
    assert!(json.contains("\"unidad\":\"kg\""));
    assert!(json.contains("\"eventos\":[]"));
    assert!(
        !run(&["horno", "--presion", "1", "--presion", "3"])
            .status
            .success()
    );
}
