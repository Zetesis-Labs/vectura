use std::io::Write;
use std::process::{Command, Stdio};

fn call(command: &str, data: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_motor-gestion"))
        .args([command, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(data.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

const MINIMAL: &str = r#"{"version":1,"nombre":"isla","paso_s":1,"hasta_s":4,"recursos":[],"procesos":[],"ordenes":[]}"#;

#[test]
fn validar_no_avanza_el_reloj() {
    let out = call("validar", MINIMAL);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        report,
        serde_json::json!({"valido":true,"escenario":"isla","version":1})
    );
}

const HUERTO: &str = r#"{
    "version":1,"nombre":"huerto","paso_s":2,"hasta_s":6,
    "recursos":[
        {"id":"agua","unidad":"L","almacen":{"inicial":20,"capacidad":20}},
        {"id":"luz","unidad":"J","suministro":{"tasa_s":3}},
        {"id":"fruta","unidad":"kg","almacen":{"inicial":0,"capacidad":10}}
    ],
    "procesos":[{"id":"regar","duracion_pasos":1,"repetir":true,"entradas":[
        {"recurso":"agua","unidad":"L","lote":5},
        {"recurso":"luz","unidad":"J","flujo_s":3}],
        "salidas":[{"recurso":"fruta","unidad":"kg","cantidad":2}]}],
    "ordenes":[{"en_s":4,"recurso":"luz","suministro":{"tasa_s":0,"unidad":"J"}}]
}"#;

#[test]
fn ejecutar_aplica_lotes_flujos_y_ordenes_con_pasos_de_dos_segundos() {
    let out = call("ejecutar", HUERTO);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["saldos"], serde_json::json!({"fruta":4,"agua":10}));
    assert_eq!(report["balances"]["luz"]["consumido"], 12);
    assert_eq!(report["eventos"][2]["codigo"], "insufficient_supply");
}

fn rejected(command: &str, data: &str) -> serde_json::Value {
    let output = call(command, data);
    assert!(
        !output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stdout.is_empty());
    serde_json::from_slice(&output.stderr).unwrap()
}

#[test]
fn validar_rechaza_ordenes_fuera_de_la_ventana_y_desalineadas_antes_de_simular() {
    for time in [3, 6] {
        let data = HUERTO.replace("\"en_s\":4", &format!("\"en_s\":{time}"));
        let error = rejected("validar", &data);
        assert_eq!(error["codigo"], "invalid_order");
        assert_eq!(error["ruta"], "$.ordenes");
        assert_eq!(rejected("ejecutar", &data), error);
    }
}

fn file(command: &str, name: &str, options: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_motor-gestion"))
        .args([command, &format!("../escenarios/{name}.json")])
        .args(options)
        .output()
        .unwrap()
}

#[test]
fn las_trazas_del_horno_coinciden_con_la_referencia_rust() {
    for (name, args) in [
        ("horno", vec!["horno"]),
        ("horno-corte", vec!["horno", "--corte", "4"]),
    ] {
        let rust = Command::new(env!("CARGO_BIN_EXE_motor-gestion"))
            .args(args)
            .output()
            .unwrap();
        let data = file("ejecutar", name, &[]);
        assert!(
            data.status.success(),
            "{}",
            String::from_utf8_lossy(&data.stderr)
        );
        assert!(rust.status.success());
        assert_eq!(data.stdout, rust.stdout);
    }
}

#[test]
fn mercado_compara_la_misma_economia_con_menos_transporte() {
    for (name, stock, received) in [("mercado", 6, 9), ("mercado-escaso", 2, 5)] {
        let out = file("ejecutar", name, &["--resumen"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            report["saldos"],
            serde_json::json!({"fruta":stock,"caja":15})
        );
        assert_eq!(report["balances"]["transporte"]["consumido"], received);
        assert_eq!(report["eventos"], serde_json::json!([]));
    }
    assert!(!file("validar", "horno", &["--resumen"]).status.success());
    assert!(
        !file("ejecutar", "horno", &["--corte", "3"])
            .status
            .success()
    );
}

#[test]
fn los_errores_indican_el_campo_que_debe_corregirse() {
    for (from, to, code, path) in [
        (
            "\"version\":1",
            "\"version\":2",
            "unsupported_version",
            "$.version",
        ),
        (
            "\"nombre\":\"huerto\"",
            "\"nombre\":\" \"",
            "invalid_name",
            "$.nombre",
        ),
        (
            "\"hasta_s\":6",
            "\"hasta_s\":7",
            "invalid_time",
            "$.hasta_s",
        ),
        (
            "\"hasta_s\":6",
            "\"hasta_s\":200000",
            "invalid_time",
            "$.hasta_s",
        ),
        (
            "\"recurso\":\"agua\"",
            "\"recurso\":\"hielo\"",
            "unknown_resource",
            "$.procesos[0].entradas[0].recurso",
        ),
        (
            "\"unidad\":\"L\",\"lote\"",
            "\"unidad\":\"mL\",\"lote\"",
            "unit_mismatch",
            "$.procesos[0].entradas[0].unidad",
        ),
        (
            "\"id\":\"fruta\"",
            "\"id\":\"agua\"",
            "duplicate_id",
            "$.recursos[2].id",
        ),
        (
            "\"lote\":5",
            "\"flujo_s\":1,\"lote\":5",
            "demand_kind",
            "$.procesos[0].entradas[0]",
        ),
        (
            "\"lote\":5",
            "\"lote\":0",
            "invalid_quantity",
            "$.procesos[0].entradas[0]",
        ),
        (
            "\"lote\":5",
            "\"lote\":5,\"min_bar\":2",
            "unknown_pressure",
            "$.procesos[0].entradas[0].min_bar",
        ),
        (
            "\"tasa_s\":3",
            "\"tasa_s\":18446744073709551615",
            "rate_overflow",
            "$.recursos[1].suministro.tasa_s",
        ),
        (
            "\"lote\":5",
            "\"lote\":5,\"flujo_s\":null",
            "invalid_json",
            "$",
        ),
        ("\"lote\":5", "\"lote\":5,\"lote\":4", "invalid_json", "$"),
        ("\"lote\":5", "\"lot\":5", "invalid_json", "$"),
    ] {
        let data = HUERTO.replace(from, to);
        assert_ne!(HUERTO, data);
        let err = rejected("validar", &data);
        assert_eq!(err["codigo"], code, "{err}");
        assert_eq!(err["ruta"], path, "{err}");
        assert_eq!(rejected("ejecutar", &data), err);
    }
}

#[test]
fn las_ordenes_de_presion_solo_cambian_mediciones() {
    let mut d: serde_json::Value =
        serde_json::from_str(include_str!("../../escenarios/horno.json")).unwrap();
    d["ordenes"] = serde_json::json!([
        {"en_s":2,"recurso":"agua","presion_bar":1},
        {"en_s":5,"recurso":"agua","presion_bar":3}
    ]);
    let out = call("ejecutar", &d.to_string());
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["saldos"]["agua"], 86);
    assert_eq!(report["eventos"][2]["codigo"], "low_pressure");
    assert_eq!(report["eventos"][5]["consumido"]["agua"], 2);
    d["recursos"][0]["presion"] = serde_json::json!({"garantia_bar":3});
    assert_eq!(
        rejected("validar", &d.to_string())["codigo"],
        "invalid_order"
    );
}

#[test]
fn los_registros_exigen_objetos_con_claves_y_no_listas_posicionales() {
    for data in [
        r#"[1,"isla",1,4,[],[],[]]"#.to_owned(),
        HUERTO.replace(r#"{"inicial":20,"capacidad":20}"#, "[20,20]"),
        HUERTO.replace(
            r#"{"recurso":"agua","unidad":"L","lote":5}"#,
            r#"["agua","L",5]"#,
        ),
    ] {
        for cmd in ["validar", "ejecutar"] {
            assert_eq!(rejected(cmd, &data)["codigo"], "invalid_json");
        }
    }
}
