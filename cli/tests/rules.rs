use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn call(command: &str, data: &Value) -> Result<Value, Value> {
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
        .write_all(data.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    if out.status.success() {
        Ok(serde_json::from_slice(&out.stdout).unwrap())
    } else {
        assert!(out.stdout.is_empty());
        Err(serde_json::from_slice(&out.stderr).unwrap())
    }
}

fn market() -> Value {
    let mut data: Value =
        serde_json::from_str(include_str!("../../escenarios/mercado-escaso.json")).unwrap();
    data["procesos"][3]["salidas"][0]["formula"] =
        json!(r#"if stock("fruta") < 10 { base * 2 } else { base }"#);
    data
}

#[test]
fn el_precio_depende_del_saldo_al_abrir_y_se_reserva_antes_de_vender() {
    let mut d = market();
    assert_eq!(call("validar", &d).unwrap()["valido"], true);
    let r = call("ejecutar", &d).unwrap();
    assert_eq!(r["saldos"], json!({"caja":20,"fruta":2}));
    d["recursos"][1]["almacen"]["capacidad"] = json!(15);
    let full = call("ejecutar", &d).unwrap();
    assert_eq!(full["saldos"], json!({"caja":10,"fruta":7}));
    assert_eq!(full["eventos"][11]["codigo"], "output_full");
}

fn greenhouse() -> Value {
    serde_json::from_str(include_str!("../../escenarios/invernadero.json")).unwrap()
}

#[test]
fn las_ordenes_actualizan_la_presion_antes_de_cultivar_y_la_parada_libera_el_agua() {
    for (source, kg) in [
        (include_str!("../../escenarios/invernadero.json"), 10),
        (
            include_str!("../../escenarios/invernadero-mejorado.json"),
            13,
        ),
    ] {
        let d: Value = serde_json::from_str(source).unwrap();
        let r = call("ejecutar", &d).unwrap();
        assert_eq!(r["saldos"]["agua"], 14);
        assert_eq!(r["saldos"]["cosecha"], kg);
        assert_eq!(r["eventos"][2]["codigo"], "condition_false");
        assert_eq!(r["eventos"][2]["consumido"], json!({}));
    }
    let mut d = greenhouse();
    d["recursos"][0]["limite_s"] = json!(2);
    d["procesos"].as_array_mut().unwrap().push(json!({
        "id":"reserva","duracion_pasos":1,"cuando":"tiempo_s == 2",
        "entradas":[{"recurso":"agua","unidad":"L","lote":2}]
    }));
    let r = call("ejecutar", &d).unwrap();
    assert_eq!(r["saldos"]["agua"], 12);
    assert_eq!(r["progreso"]["reserva"]["completados"], 1);
}

#[test]
fn las_reglas_invalidas_fallan_antes_del_primer_paso_con_la_ruta_original() {
    for text in [
        "1",
        "base > 0",
        "stock(\"ausente\") == 0",
        "stock(\"agua\") > presion(\"agua\")",
        "true || loop {}",
        "1 < 2 < 3",
        &"!".repeat(90),
    ] {
        let mut d = greenhouse();
        d["procesos"][0]["cuando"] = json!(text);
        let err = call("validar", &d).unwrap_err();
        assert_eq!(err["codigo"], "invalid_rule");
        assert_eq!(err["ruta"], "$.procesos[0].cuando");
        assert_eq!(call("ejecutar", &d).unwrap_err(), err);
    }
    for text in [
        "true",
        "stock(\"fruta\")",
        "stock(\"transporte\")",
        "presion(\"fruta\")",
        "base + tiempo_s",
        "base * base",
        "",
    ] {
        let mut d = market();
        d["procesos"][3]["salidas"][0]["formula"] = json!(text);
        let err = call("validar", &d).unwrap_err();
        assert_eq!(err["ruta"], "$.procesos[3].salidas[0].formula");
    }
}

#[test]
fn los_fallos_de_calculo_identifican_el_paso_y_respetan_el_cortocircuito() {
    let mut d = greenhouse();
    d["procesos"][0]["cuando"] = json!("!(false || false) && (true || 1 / 0 == 0)");
    for (bad, reason) in [
        ("base / 0", "division by zero"),
        ("base - 9", "underflow"),
        ("base + 18446744073709551615", "overflow"),
        ("base % 0", "remainder by zero"),
    ] {
        d["procesos"][0]["salidas"][0]["formula"] =
            json!(format!("if tiempo_s == 2 {{ {bad} }} else {{ base }}"));
        let err = call("ejecutar", &d).unwrap_err();
        assert_eq!(err["codigo"], "rule_evaluation");
        assert_eq!(err["tiempo"], 2);
        assert!(err["error"].as_str().unwrap().contains(reason));
    }
    d["procesos"][0]["salidas"][0]["formula"] =
        json!("if false { base / 0 } else { base + 1 * 2 }");
    let r = call("ejecutar", &d).unwrap();
    assert_eq!(r["saldos"]["cosecha"], 18);
    assert_eq!(r["eventos"][3]["codigo"], "output_full");
}

#[test]
fn se_comprueba_la_cantidad_calculada_al_entregar_y_no_se_repite_el_lote() {
    let mut d = greenhouse();
    d["recursos"][2]["almacen"]["capacidad"] = json!(2);
    d["procesos"][0]["duracion_pasos"] = json!(2);
    d["procesos"][0]["repetir"] = json!(false);
    d["procesos"][0]["salidas"][0]["formula"] = json!("if tiempo_s < 3 { base } else { base / 2 }");
    let r = call("ejecutar", &d).unwrap();
    assert_eq!(r["eventos"][1]["codigo"], "output_full");
    assert_eq!(r["eventos"][2]["codigo"], "condition_false");
    assert_eq!(r["eventos"][3]["producido"]["cosecha"], 2);
    assert_eq!(r["saldos"]["agua"], 18);
    assert_eq!(r["progreso"]["cultivar"]["completados"], 1);
}
