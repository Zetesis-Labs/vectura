use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn call(command: &str, data: &Value, summary: bool) -> Result<Value, Value> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_motor-gestion"));
    cmd.args([command, "-"]);
    if summary {
        cmd.arg("--resumen");
    }
    let mut child = cmd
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

fn series() -> Value {
    json!({
        "version":1,"nombre":"serie","paso_s":1,"hasta_s":1,
        "nodos":[{"id":"a","x":0,"y":0},{"id":"b","x":-2,"y":0},{"id":"c","x":-2,"y":1}],
        "tramos":[
            {"id":"ab","desde":"a","hasta":"b","recurso":"agua","unidad":"L","capacidad_s":10,"perdida_pb":1000},
            {"id":"bc","desde":"b","hasta":"c","recurso":"agua","unidad":"L","capacidad_s":8,"perdida_pb":2500}],
        "recursos":[{"id":"agua","nodo":"a","unidad":"L","almacen":{"inicial":10,"capacidad":10}}],
        "procesos":[{"id":"riego","nodo":"c","duracion_pasos":1,"entradas":[
            {"recurso":"agua","unidad":"L","flujo_s":6,"rutas":[["ab","bc"]]}]}],
        "ordenes":[]
    })
}

#[test]
fn validar_acepta_recurso_hidraulico_con_resistencia_cero_y_unidad_del_tramo() {
    let mut d = series();
    d["recursos"][0]["modelo_red"] = json!("hidraulico");
    d["recursos"][0]["presion"] = json!({"medida_bar": 4});
    d["tramos"][0]["resistencia_mbar"] = json!(0);
    d["tramos"][1]["resistencia_mbar"] = json!(12);
    assert_eq!(call("validar", &d, false).unwrap()["valido"], true);
}

#[test]
fn validar_rechaza_parametros_hidraulicos_incompletos_y_resistencia_simple() {
    let mut d = series();
    d["recursos"][0]["modelo_red"] = json!("hidraulico");
    d["recursos"][0]["presion"] = json!({"medida_bar": 4});
    d["tramos"][0]["resistencia_mbar"] = json!(0);
    d["tramos"][1]["resistencia_mbar"] = json!(12);
    for (change, code, path) in [
        ("node", "hydraulic_node", "$.recursos[0].nodo"),
        ("pressure", "hydraulic_pressure", "$.recursos[0].presion"),
        ("guaranteed", "hydraulic_pressure", "$.recursos[0].presion"),
        (
            "resistance",
            "hydraulic_resistance",
            "$.tramos[0].resistencia_mbar",
        ),
        ("unit", "unit_mismatch", "$.tramos[0].unidad"),
    ] {
        let mut bad = d.clone();
        match change {
            "node" => {
                bad["recursos"][0].as_object_mut().unwrap().remove("nodo");
            }
            "pressure" => {
                bad["recursos"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("presion");
            }
            "guaranteed" => {
                bad["recursos"][0]["presion"] = json!({"garantia_bar": 4});
            }
            "resistance" => {
                bad["tramos"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("resistencia_mbar");
            }
            "unit" => {
                bad["tramos"][0]["unidad"] = json!("ml");
            }
            _ => unreachable!(),
        }
        let e = call("validar", &bad, false).unwrap_err();
        assert_eq!(e["codigo"], code, "{change}: {e}");
        assert_eq!(e["ruta"], path, "{change}: {e}");
    }
    let mut simple = series();
    simple["tramos"][0]["resistencia_mbar"] = json!(0);
    let e = call("validar", &simple, false).unwrap_err();
    assert_eq!(e["codigo"], "simple_resistance");
    assert_eq!(e["ruta"], "$.tramos[0].resistencia_mbar");
}

#[test]
fn validar_rechaza_modelo_desconocido_y_campos_nulos_o_ajenos() {
    let mut d = series();
    d["recursos"][0]["modelo_red"] = json!("otro");
    let e = call("validar", &d, false).unwrap_err();
    assert_eq!(e["codigo"], "invalid_network_model");
    assert_eq!(e["ruta"], "$.recursos[0].modelo_red");

    for (field, value) in [("modelo_red", Value::Null), ("ajeno", json!(1))] {
        let mut bad = series();
        bad["recursos"][0][field] = value;
        let e = call("validar", &bad, false).unwrap_err();
        assert_eq!(e["codigo"], "invalid_json", "{field}: {e}");
        assert!(
            e["error"]
                .as_str()
                .unwrap()
                .contains(if field == "modelo_red" { "null" } else { field }),
            "{e}"
        );
    }
    for value in [Value::Null, json!("12"), json!(-1)] {
        let mut bad = series();
        bad["tramos"][0]["resistencia_mbar"] = value;
        let e = call("validar", &bad, false).unwrap_err();
        assert_eq!(e["codigo"], "invalid_json", "{e}");
    }
}

#[test]
fn dos_tramos_se_cobran_en_origen_y_se_miden_por_separado() {
    let d = series();
    assert_eq!(call("validar", &d, false).unwrap()["valido"], true);
    let r = call("ejecutar", &d, false).unwrap();
    assert_eq!(r["saldos"]["agua"], 0);
    assert_eq!(r["balances"]["agua"]["consumido"], 10);
    assert_eq!(r["balances"]["agua"]["perdido"], 4);
    assert_eq!(r["tramos"]["ab"]["enviado"], 10);
    assert_eq!(r["tramos"]["ab"]["recibido"], 8);
    assert_eq!(r["tramos"]["bc"]["enviado"], 8);
    assert_eq!(r["tramos"]["bc"]["recibido"], 6);
    assert_eq!(r["eventos"][0]["entregado"]["agua"], 6);
    assert_eq!(r["eventos"][0]["rutas"]["agua"], json!(["ab", "bc"]));
}

#[test]
fn las_rutas_invalidas_se_diagnostican_antes_de_simular() {
    for paths in [
        json!([]),
        json!([[]]),
        json!([["missing"]]),
        json!([["bc", "ab"]]),
        json!([["ab"]]),
        json!([["ab", "bc"], ["ab", "bc"]]),
    ] {
        let mut d = series();
        d["procesos"][0]["entradas"][0]["rutas"] = paths;
        let error = call("validar", &d, false).unwrap_err();
        assert_eq!(error["codigo"], "invalid_route", "{error}");
        assert_eq!(error["ruta"], "$.procesos[0].entradas[0].rutas");
        assert_eq!(error, call("ejecutar", &d, false).unwrap_err());
    }
    let mut d = series();
    d["tramos"][0]["unidad"] = json!("ml");
    let e = call("validar", &d, false).unwrap_err();
    assert_eq!(e["codigo"], "unit_mismatch");
    assert_eq!(e["ruta"], "$.tramos[0].unidad");
}

#[test]
fn un_corte_no_desperdicia_agua_ni_electricidad_y_la_reserva_sigue_el_orden_declarado() {
    let cut: Value =
        serde_json::from_str(include_str!("../../escenarios/riego-cortes.json")).unwrap();
    let r = call("ejecutar", &cut, false).unwrap();
    assert_eq!(r["saldos"]["agua"], 70);
    assert_eq!(
        r["balances"]["agua"],
        json!({"unidad":"L","consumido":30,"entregado":24,"perdido":6,"producido":0})
    );
    assert_eq!(r["balances"]["red"]["consumido"], 9);
    assert_eq!(r["eventos"][1]["codigo"], "link_capacity");
    assert_eq!(r["eventos"][3]["codigo"], "link_closed");
    for i in [4, 5] {
        assert_eq!(r["eventos"][i]["consumido"], json!({}));
    }
    assert_eq!(r["eventos"][7]["proceso"], "B");
    assert_eq!(r["eventos"][7]["entregado"]["agua"], 8);
    let summary = call("ejecutar", &cut, true).unwrap();
    assert_eq!(summary["tramos"], r["tramos"]);
    assert_eq!(summary["eventos"], json!([]));

    let mut backup: Value =
        serde_json::from_str(include_str!("../../escenarios/riego-reserva.json")).unwrap();
    for (open, capacity, selected) in [
        (false, 10, "reserva"),
        (true, 7, "reserva"),
        (true, 8, "rama-b"),
    ] {
        backup["ordenes"][0]["activo"] = json!(open);
        backup["tramos"][2]["capacidad_s"] = json!(capacity);
        let r = call("ejecutar", &backup, false).unwrap();
        assert_eq!(r["saldos"]["agua"], 60);
        assert_eq!(r["tramos"][selected]["recibido"], 16);
        assert_eq!(
            r["eventos"][3]["rutas"]["agua"],
            json!(["troncal", selected])
        );
    }
}

#[test]
fn si_falta_agua_el_diagnostico_indica_la_cantidad_bruta_en_origen() {
    let mut d = series();
    d["recursos"][0]["almacen"]["inicial"] = json!(4);
    let r = call("ejecutar", &d, false).unwrap();
    assert_eq!(r["eventos"][0]["codigo"], "insufficient_supply");
    assert_eq!(
        r["eventos"][0]["bloqueo"],
        "insufficient agua: need 10, available 4"
    );
    assert_eq!(r["tramos"]["ab"]["enviado"], 0);
}

#[test]
fn la_presion_final_depende_de_quienes_comparten_la_troncal_en_cada_paso() {
    let d: Value =
        serde_json::from_str(include_str!("../../escenarios/riego-presion.json")).unwrap();
    let r = call("ejecutar", &d, false).unwrap();
    let events = &r["eventos"];
    assert_eq!(events[0]["presion_entrega_mbar"], json!({"agua":3000}));
    assert_eq!(events[1]["codigo"], "delivery_pressure");
    assert_eq!(events[1]["consumido"], json!({}));
    for i in [2, 3] {
        assert_eq!(events[i]["presion_entrega_mbar"]["agua"], 3200);
    }
    assert_eq!(events[4]["presion_entrega_mbar"]["agua"], 4000);
    assert_eq!(events[5]["codigo"], "link_closed");
    assert_eq!(events[6]["codigo"], "delivery_pressure");
    assert_eq!(events[7]["presion_entrega_mbar"]["agua"], 2000);
    assert_eq!(
        r["balances"]["agua"],
        json!({"unidad":"L","consumido":50,"entregado":40,"perdido":10,"producido":0})
    );
    assert_eq!(r["balances"]["red"]["consumido"], 15);
    let summary = call("ejecutar", &d, true).unwrap();
    assert_eq!(r["balances"], summary["balances"]);
    let simple: Value =
        serde_json::from_str(include_str!("../../escenarios/riego-simple.json")).unwrap();
    let s = call("ejecutar", &simple, false).unwrap();
    assert_eq!(s["balances"]["agua"]["entregado"], 56);
    assert!(s["eventos"][0].get("presion_entrega_mbar").is_none());
}
