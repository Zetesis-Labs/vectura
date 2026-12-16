//! Demostraciones reproducibles con salida JSON y sin reloj de pared.
mod definition;
mod external;
mod measure;
pub use external::run_native;
use motor_gestion::{Block, Demand, Order, Plan, Pressure, Process, Report, Resource, RunOptions};
use std::collections::BTreeMap;
use std::fmt::Write;

const HELP: &str = "Uso: motor-gestion <escenario> [opciones]
       motor-gestion validar <fichero.json | ->
       motor-gestion ejecutar <fichero.json | -> [--resumen]
Escenarios: horno, dos-consumidores, panaderias, plantas, cadena
  --corte SEGUNDO    corta la electricidad del horno
  --presion BAR      presión de entrada del horno (por defecto 3)
  --hasta SEGUNDO    instante final exclusivo, máximo 100000 en esta demo
  --resumen          conserva balances y progreso sin eventos
  --help             muestra esta ayuda
Salida JSON. Las órdenes deben ser anteriores al instante final.
";

#[derive(Default)]
struct Options {
    cut: Option<u64>,
    pressure: Option<u64>,
    until: Option<u64>,
    summary: bool,
}
fn parse_args(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut args = args;
    let mut options = Options::default();
    while let Some(flag) = args.next() {
        let target = match flag.as_str() {
            "--resumen" if !options.summary => {
                options.summary = true;
                continue;
            }
            "--corte" => &mut options.cut,
            "--presion" => &mut options.pressure,
            "--hasta" => &mut options.until,
            _ => return Err(format!("opción desconocida o repetida {flag}")),
        };
        if target.is_some() {
            return Err(format!("opción repetida {flag}"));
        }
        let raw = args
            .next()
            .ok_or_else(|| format!("falta el valor de {flag}"))?;
        *target = Some(
            raw.parse::<u64>()
                .map_err(|_| format!("valor inválido de {flag}"))?,
        );
    }
    Ok(options)
}

struct Scenario {
    resources: Vec<Resource>,
    processes: Vec<Process>,
    orders: Vec<Order>,
    until: u64,
}

fn scenario(name: &str, options: Options) -> Result<Scenario, String> {
    if name != "horno" && (options.pressure.is_some() || options.cut.is_some()) {
        return Err("--corte y --presion requieren el escenario horno".into());
    }
    let mut s = match name {
        "horno" => Scenario {
            resources: vec![
                Resource::stock("agua", 100, 100)
                    .unit("L")
                    .pressure(Pressure::Measured(options.pressure.unwrap_or(3)))
                    .limit(2),
                Resource::supply("electricidad", 180).unit("J").period(10),
            ],
            processes: vec![
                Process::new("horno", 10)
                    .needs(Demand::flow("agua", (2, "L")).pressure(3))
                    .needs(Demand::flow("electricidad", (180, "J"))),
            ],
            orders: options
                .cut
                .map(|t| vec![Order::supply(t, "electricidad", (0, "J"))])
                .unwrap_or_default(),
            until: 10,
        },
        "dos-consumidores" => Scenario {
            resources: vec![
                Resource::stock("agua", 2, 2).unit("L").limit(2),
                Resource::supply("electricidad", 0).unit("J"),
            ],
            processes: vec![
                Process::new("primero", 1)
                    .needs(Demand::flow("agua", (2, "L")))
                    .needs(Demand::flow("electricidad", (1, "J"))),
                Process::new("segundo", 1).needs(Demand::flow("agua", (2, "L"))),
            ],
            orders: vec![],
            until: 1,
        },
        "panaderias" => Scenario {
            resources: vec![Resource::stock("sacos", 10, 10).unit("saco")],
            processes: vec![
                Process::new("nueva", 1).needs(Demand::batch("sacos", (8, "saco"))),
                Process::new("antigua", 1)
                    .needs(Demand::batch("sacos", (8, "saco")))
                    .waiting(2),
            ],
            orders: vec![],
            until: 1,
        },
        "plantas" => Scenario {
            resources: vec![Resource::stock("agua", 12, 12).unit("L").limit(12)],
            processes: vec![
                Process::new("planta-pequena", 1)
                    .needs(Demand::flow("agua", (6, "L")))
                    .proportional(),
                Process::new("planta-grande", 1)
                    .needs(Demand::flow("agua", (12, "L")))
                    .proportional(),
            ],
            orders: vec![],
            until: 1,
        },
        "cadena" => Scenario {
            resources: vec![
                Resource::stock("mineral", 6, 6).unit("kg"),
                Resource::stock("placas", 0, 2).unit("placa"),
                Resource::stock("piezas", 0, 3).unit("pieza"),
                Resource::supply("red", 180).unit("J").period(10),
            ],
            processes: vec![
                Process::new("fundicion", 2)
                    .needs(Demand::batch("mineral", (2, "kg")))
                    .needs(Demand::flow("red", (180, "J")))
                    .produces("placas", (1, "placa"))
                    .repeat(),
                Process::new("taller", 1)
                    .needs(Demand::batch("placas", (1, "placa")))
                    .produces("piezas", (1, "pieza"))
                    .repeat(),
            ],
            orders: vec![],
            until: 7,
        },
        _ => return Err(format!("escenario desconocido {name}")),
    };
    if let Some(t) = options.until {
        s.until = t;
    }
    if s.until > 100_000 {
        return Err("--hasta admite hasta 100000 segundos en esta demo".into());
    }
    Ok(s)
}
fn quote(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c <= '\u{001f}' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
fn code(reason: &Block) -> &'static str {
    match reason {
        Block::LinkClosed { .. } => "link_closed",
        Block::LinkCapacity { .. } => "link_capacity",
        Block::ConditionFalse => "condition_false",
        Block::FlowLimit { .. } => "flow_limit",
        Block::DeliveryPressure { .. } => "delivery_pressure",
        Block::Pressure { .. } => "low_pressure",
        Block::Insufficient { .. } => "insufficient_supply",
        Block::OutputFull { .. } => "output_full",
        Block::Unavailable { .. } => "upstream_unavailable",
    }
}

fn render(name: &str, r: &Report) -> String {
    let state = &r.state;
    let mut out = format!(
        "{{\"escenario\":{},\"tiempo\":{},\"saldos\":{{",
        quote(name),
        state.time()
    );
    for (i, (id, amount)) in state.stocks().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(out, "{}:{}", quote(id), amount).unwrap();
    }
    out.push_str("},\"balances\":{");
    for (i, (id, unit, b)) in state.balances().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(
            out,
            "{}:{{\"unidad\":{},\"consumido\":{},\"producido\":{}",
            quote(id),
            quote(unit),
            b.consumed,
            b.produced
        )
        .unwrap();
        if state.links().len() != 0 {
            write!(
                out,
                ",\"entregado\":{},\"perdido\":{}",
                b.consumed - b.lost,
                b.lost
            )
            .unwrap();
        }
        out.push('}');
    }
    if state.links().len() != 0 {
        out.push_str("},\"tramos\":{");
        for (i, (id, resource, length, link)) in state.links().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write!(out,"{}:{{\"recurso\":{},\"distancia\":{},\"activo\":{},\"enviado\":{},\"recibido\":{},\"perdido\":{}}}",
                quote(id),quote(resource),length,link.active,link.sent,link.received,link.lost()).unwrap();
        }
    }
    out.push_str("},\"progreso\":{");
    for (i, (id, p)) in state.processes().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(
            out,
            "{}:{{\"pasos\":{},\"completados\":{},\"espera\":{},\"carencia\":{}}}",
            quote(id),
            p.steps,
            p.completed,
            p.waiting,
            p.shortage
        )
        .unwrap();
    }
    out.push_str("},\"eventos\":[");
    for (i, e) in r.events.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(
            out,
            "{{\"tiempo\":{},\"proceso\":{}",
            e.at,
            quote(&e.process)
        )
        .unwrap();
        for (key, movements) in [("consumido", &e.consumed), ("producido", &e.produced)] {
            write!(out, ",\"{key}\":{{").unwrap();
            for (j, (id, amount)) in movements.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                write!(out, "{}:{}", quote(id), amount).unwrap();
            }
            out.push('}');
        }
        if !e.deliveries.is_empty() {
            let delivered: BTreeMap<_, _> =
                e.deliveries.iter().map(|(id, d)| (id, d.amount)).collect();
            let routes: BTreeMap<_, _> =
                e.deliveries.iter().map(|(id, d)| (id, &d.route)).collect();
            write!(
                out,
                ",\"entregado\":{},\"rutas\":{}",
                serde_json::to_string(&delivered).unwrap(),
                serde_json::to_string(&routes).unwrap()
            )
            .unwrap();
            let pressures: BTreeMap<_, _> = e
                .deliveries
                .iter()
                .filter_map(|(id, d)| d.pressure_mbar.map(|mbar| (id, mbar)))
                .collect();
            if !pressures.is_empty() {
                write!(
                    out,
                    ",\"presion_entrega_mbar\":{}",
                    serde_json::to_string(&pressures).unwrap()
                )
                .unwrap();
            }
        }
        if let Some(reason) = &e.block {
            write!(
                out,
                ",\"bloqueo\":{},\"codigo\":{}",
                quote(&reason.to_string()),
                quote(code(reason))
            )
            .unwrap();
        } else {
            out.push_str(",\"bloqueo\":null,\"codigo\":null");
        }
        out.push('}');
    }
    out.push_str("]}");
    out
}

pub fn main() {
    let mut args = std::env::args().skip(1);
    let Some(name) = args.next() else {
        eprint!("{HELP}");
        std::process::exit(2)
    };
    if name == "--help" || name == "-h" {
        print!("{HELP}");
        return;
    }
    if matches!(name.as_str(), "validar" | "ejecutar" | "generar") {
        match external::command(&name, args) {
            Ok(output) => println!("{output}"),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(2);
            }
        }
        return;
    }
    let mut trace = true;
    let scenario = parse_args(args)
        .and_then(|options| {
            trace = !options.summary;
            scenario(&name, options)
        })
        .unwrap_or_else(|e| {
            eprintln!("{{\"error\":{}}}", quote(&e));
            std::process::exit(2)
        });
    let result = Plan::prepare(1, scenario.resources, scenario.processes).and_then(|p| {
        p.run(
            &p.start(),
            scenario.until,
            &scenario.orders,
            RunOptions {
                trace,
                ..Default::default()
            },
        )
    });
    match result {
        Ok(r) => println!("{}", render(&name, &r)),
        Err(e) => {
            eprintln!("{{\"error\":{}}}", quote(&e.message));
            std::process::exit(1);
        }
    }
}
