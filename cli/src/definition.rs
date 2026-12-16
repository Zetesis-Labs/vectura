//! Translate a versioned document once. Only typed simulation data reaches the engine.
use motor_gestion::{Demand, Link, Node, Order, Plan, Pressure, Process, Resource};
use serde::Deserialize;
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;

// Serde's derived struct readers also accept positional tuples. Restrict every
// document record to a map and forward its keys without losing duplicate fields.
struct Object<T>(T);
impl<T> std::ops::Deref for Object<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct MapOnly<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for MapOnly<T> {
            type Value = Object<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("un objeto JSON con claves explícitas")
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }
        d.deserialize_map(MapOnly(PhantomData))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    version: u64,
    nombre: String,
    paso_s: u64,
    hasta_s: u64,
    #[serde(default)]
    nodos: Vec<Object<NodeDef>>,
    #[serde(default)]
    tramos: Vec<Object<LinkDef>>,
    recursos: Vec<Object<ResourceDef>>,
    procesos: Vec<Object<ProcessDef>>,
    ordenes: Vec<Object<OrderDef>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeDef {
    id: String,
    x: i64,
    y: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkDef {
    id: String,
    desde: String,
    hasta: String,
    recurso: String,
    unidad: String,
    capacidad_s: u64,
    #[serde(default, deserialize_with = "present")]
    resistencia_mbar: Option<u64>,
    #[serde(default)]
    perdida_pb: u64,
    #[serde(default = "default_true")]
    activo: bool,
}
fn default_true() -> bool {
    true
}
#[derive(Default, Deserialize)]
#[serde(from = "String")]
enum NetworkModel {
    #[default]
    Simple,
    Hydraulic,
    // Preserve the name for a diagnostic with the resource's JSON path.
    Unknown(String),
}
impl From<String> for NetworkModel {
    fn from(name: String) -> Self {
        match name.as_str() {
            "simple" => Self::Simple,
            "hidraulico" => Self::Hydraulic,
            _ => Self::Unknown(name),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceDef {
    id: String,
    #[serde(default)]
    modelo_red: NetworkModel,
    #[serde(default, deserialize_with = "present")]
    nodo: Option<String>,
    unidad: String,
    #[serde(default, deserialize_with = "present")]
    almacen: Option<Object<Stock>>,
    #[serde(default, deserialize_with = "present")]
    suministro: Option<Object<Supply>>,
    #[serde(default, deserialize_with = "present")]
    limite_s: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    periodo_pasos: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    presion: Option<Object<PressureDef>>,
    #[serde(default)]
    requiere: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PressureDef {
    #[serde(default, deserialize_with = "present")]
    medida_bar: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    garantia_bar: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stock {
    inicial: u64,
    capacidad: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Supply {
    tasa_s: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProcessDef {
    #[serde(default, deserialize_with = "present")]
    cuando: Option<String>,
    id: String,
    #[serde(default, deserialize_with = "present")]
    nodo: Option<String>,
    duracion_pasos: u64,
    entradas: Vec<Object<Input>>,
    #[serde(default)]
    salidas: Vec<Object<Output>>,
    #[serde(default)]
    repetir: bool,
    #[serde(default)]
    proporcional: bool,
    #[serde(default)]
    espera_pasos: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    recurso: String,
    unidad: String,
    #[serde(default, deserialize_with = "present")]
    lote: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    flujo_s: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    min_bar: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    rutas: Option<Vec<Vec<String>>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    recurso: String,
    unidad: String,
    cantidad: u64,
    #[serde(default, deserialize_with = "present")]
    formula: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OrderDef {
    en_s: u64,
    #[serde(default, deserialize_with = "present")]
    recurso: Option<String>,
    #[serde(default, deserialize_with = "present")]
    tramo: Option<String>,
    #[serde(default, deserialize_with = "present")]
    activo: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    suministro: Option<Object<Rate>>,
    #[serde(default, deserialize_with = "present")]
    presion_bar: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rate {
    unidad: String,
    tasa_s: u64,
}

// Optional means absent. Explicit null would otherwise silently become a default.
fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
pub(super) fn error(code: &str, path: &str, reason: impl ToString) -> Value {
    json!({"codigo":code,"ruta":path,"error":reason.to_string()})
}

type Catalog<'a> = BTreeMap<&'a str, &'a ResourceDef>;

fn reference<'a>(
    catalog: &Catalog<'a>,
    id: &str,
    unit: &str,
    path: &str,
) -> Result<&'a ResourceDef, Value> {
    let resource = catalog.get(id).ok_or_else(|| {
        error(
            "unknown_resource",
            &format!("{path}.recurso"),
            format!("recurso desconocido {id}"),
        )
    })?;
    if resource.unidad != unit {
        return Err(error(
            "unit_mismatch",
            &format!("{path}.unidad"),
            format!("{id} requiere {}, se recibió {unit}", resource.unidad),
        ));
    }
    Ok(resource)
}

fn check_rate(rate: u64, step: u64, path: &str) -> Result<(), Value> {
    if rate.checked_mul(step).is_none() {
        return Err(error(
            "rate_overflow",
            path,
            "la cantidad por paso excede u64",
        ));
    }
    Ok(())
}

impl ResourceDef {
    fn hydraulic(&self, i: usize) -> Result<bool, Value> {
        match &self.modelo_red {
            NetworkModel::Simple => Ok(false),
            NetworkModel::Hydraulic => {
                if self.nodo.is_none() {
                    return Err(error(
                        "hydraulic_node",
                        &format!("$.recursos[{i}].nodo"),
                        "el modelo hidráulico requiere nodo",
                    ));
                }
                if !matches!(
                    self.presion.as_deref(),
                    Some(PressureDef {
                        medida_bar: Some(_),
                        garantia_bar: None
                    })
                ) {
                    return Err(error(
                        "hydraulic_pressure",
                        &format!("$.recursos[{i}].presion"),
                        "el modelo hidráulico requiere presion.medida_bar sin garantia_bar",
                    ));
                }
                Ok(true)
            }
            NetworkModel::Unknown(other) => Err(error(
                "invalid_network_model",
                &format!("$.recursos[{i}].modelo_red"),
                format!("modelo de red desconocido {other}"),
            )),
        }
    }

    fn build(&self, i: usize, step: u64) -> Result<Resource, Value> {
        let hydraulic = self.hydraulic(i)?;
        let mut resource = match (&self.almacen, &self.suministro) {
            (Some(a), None) => Resource::stock(&self.id, a.inicial, a.capacidad),
            (None, Some(s)) => {
                check_rate(
                    s.tasa_s,
                    step,
                    &format!("$.recursos[{i}].suministro.tasa_s"),
                )?;
                Resource::supply(&self.id, s.tasa_s)
            }
            _ => {
                return Err(error(
                    "resource_kind",
                    &format!("$.recursos[{i}]"),
                    "se requiere almacen o suministro, exclusivamente",
                ));
            }
        };
        if let Some(q) = self.limite_s {
            resource = resource.limit(q);
        }
        if let Some(p) = &self.presion {
            resource = resource.pressure(match (p.medida_bar, p.garantia_bar) {
                (Some(q), None) => Pressure::Measured(q),
                (None, Some(q)) => Pressure::Guaranteed(q),
                _ => {
                    return Err(error(
                        "pressure_kind",
                        &format!("$.recursos[{i}].presion"),
                        "se requiere medida_bar o garantia_bar, exclusivamente",
                    ));
                }
            });
        }
        for parent in &self.requiere {
            resource = resource.requires_supply(parent);
        }
        resource = resource.period(self.periodo_pasos.unwrap_or(1));
        if let Some(node) = &self.nodo {
            resource = resource.at(node);
        }
        if hydraulic {
            resource = resource.hydraulic();
        }
        Ok(resource.unit(&self.unidad))
    }
}
impl ProcessDef {
    fn build(
        &self,
        i: usize,
        catalog: &Catalog<'_>,
        links: &BTreeSet<&str>,
    ) -> Result<Process, Value> {
        let mut process = Process::new(&self.id, self.duracion_pasos).waiting(self.espera_pasos);
        if let Some(node) = &self.nodo {
            process = process.at(node);
        }
        if let Some(condition) = &self.cuando {
            process = process.when(condition);
        }
        if self.proporcional {
            process = process.proportional();
        }
        if self.repetir {
            process = process.repeat();
        }
        for (j, d) in self.entradas.iter().enumerate() {
            let path = format!("$.procesos[{i}].entradas[{j}]");
            let r = reference(catalog, &d.recurso, &d.unidad, &path)?;
            let mut demand = match (d.lote, d.flujo_s) {
                (Some(0), None) | (None, Some(0)) => {
                    return Err(error(
                        "invalid_quantity",
                        &path,
                        "la demanda debe ser positiva",
                    ));
                }
                (Some(q), None) => Demand::batch(&d.recurso, (q, d.unidad.as_str())),
                (None, Some(q)) => Demand::flow(&d.recurso, (q, d.unidad.as_str())),
                _ => {
                    return Err(error(
                        "demand_kind",
                        &path,
                        "se requiere lote o flujo_s, exclusivamente",
                    ));
                }
            };
            if let Some(min) = d.min_bar {
                if r.presion.is_none() {
                    return Err(error(
                        "unknown_pressure",
                        &format!("{path}.min_bar"),
                        format!("{} carece de datos de presión", d.recurso),
                    ));
                }
                demand = demand.pressure(min);
            }
            if let Some(routes) = &d.rutas {
                if routes.is_empty()
                    || routes.iter().any(Vec::is_empty)
                    || routes
                        .iter()
                        .flatten()
                        .any(|id| !links.contains(id.as_str()))
                {
                    return Err(error(
                        "invalid_route",
                        &format!("{path}.rutas"),
                        "se requiere una ruta no vacía formada por tramos declarados",
                    ));
                }
                for route in routes {
                    demand = demand.via(route.iter().map(String::as_str));
                }
            }
            process = process.needs(demand);
        }
        for (j, o) in self.salidas.iter().enumerate() {
            reference(
                catalog,
                &o.recurso,
                &o.unidad,
                &format!("$.procesos[{i}].salidas[{j}]"),
            )?;
            let quantity = (o.cantidad, o.unidad.as_str());
            process = match &o.formula {
                Some(formula) => process.produces_with(&o.recurso, quantity, formula),
                None => process.produces(&o.recurso, quantity),
            };
        }
        Ok(process)
    }
}
impl OrderDef {
    fn build(&self, i: usize, step: u64) -> Result<Order, Value> {
        let order = match (
            &self.recurso,
            &self.tramo,
            &self.suministro,
            self.presion_bar,
            self.activo,
        ) {
            (Some(resource), None, Some(s), None, None) => {
                check_rate(s.tasa_s, step, &format!("$.ordenes[{i}].suministro.tasa_s"))?;
                Order::supply(self.en_s, resource, (s.tasa_s, s.unidad.as_str()))
            }
            (Some(resource), None, None, Some(bar), None) => {
                Order::pressure(self.en_s, resource, bar)
            }
            (None, Some(link), None, None, Some(active)) => Order::link(self.en_s, link, active),
            _ => {
                return Err(error(
                    "order_kind",
                    &format!("$.ordenes[{i}]"),
                    "se requiere suministro, presion_bar o tramo y activo, exclusivamente",
                ));
            }
        };
        Ok(order)
    }
}

pub(super) struct Scenario {
    pub name: String,
    pub version: u64,
    pub until: u64,
    pub steps: u64,
    pub plan: Plan,
    pub orders: Vec<Order>,
}

pub(super) fn load(bytes: &[u8]) -> Result<Scenario, Value> {
    let Object(d): Object<Definition> = serde_json::from_slice(bytes).map_err(|e| {
        json!({
            "codigo": "invalid_json", "error": e.to_string(), "ruta": "$",
            "linea": e.line(), "columna": e.column()
        })
    })?;
    let (plan, orders) = d.prepare()?;
    Ok(Scenario {
        name: d.nombre,
        version: d.version,
        until: d.hasta_s,
        steps: d.hasta_s / d.paso_s,
        plan,
        orders,
    })
}

impl Definition {
    fn check_header(&self) -> Result<(), Value> {
        if self.version != 1 {
            return Err(error(
                "unsupported_version",
                "$.version",
                format!("versión {} desconocida, se admite 1", self.version),
            ));
        }
        if self.nombre.trim().is_empty() {
            return Err(error("invalid_name", "$.nombre", "nombre vacío"));
        }
        if self.paso_s == 0 {
            return Err(error(
                "invalid_time",
                "$.paso_s",
                "el paso debe ser positivo",
            ));
        }
        if self.hasta_s == 0 || self.hasta_s > 100_000 || !self.hasta_s.is_multiple_of(self.paso_s)
        {
            return Err(error(
                "invalid_time",
                "$.hasta_s",
                "se requiere un múltiplo del paso entre 1 y 100000 segundos",
            ));
        }
        Ok(())
    }

    fn prepare(&self) -> Result<(Plan, Vec<Order>), Value> {
        self.check_header()?;
        let mut node_ids = BTreeSet::new();
        let mut nodes = Vec::new();
        for (i, n) in self.nodos.iter().enumerate() {
            if !node_ids.insert(n.id.as_str()) {
                return Err(error("duplicate_id", &format!("$.nodos[{i}].id"), &n.id));
            }
            nodes.push(Node::new(&n.id, n.x, n.y));
        }
        let mut catalog = Catalog::new();
        let mut resources = Vec::new();
        for (i, r) in self.recursos.iter().enumerate() {
            if catalog.insert(&r.id, r).is_some() {
                return Err(error("duplicate_id", &format!("$.recursos[{i}].id"), &r.id));
            }
            if let Some(node) = &r.nodo
                && !node_ids.contains(node.as_str())
            {
                return Err(error(
                    "unknown_node",
                    &format!("$.recursos[{i}].nodo"),
                    node,
                ));
            }
            resources.push(r.build(i, self.paso_s)?);
        }
        let mut link_ids = BTreeSet::new();
        let mut links = Vec::new();
        for (i, l) in self.tramos.iter().enumerate() {
            let path = format!("$.tramos[{i}]");
            if !link_ids.insert(l.id.as_str()) {
                return Err(error("duplicate_id", &format!("{path}.id"), &l.id));
            }
            for (field, node) in [("desde", &l.desde), ("hasta", &l.hasta)] {
                if !node_ids.contains(node.as_str()) {
                    return Err(error("unknown_node", &format!("{path}.{field}"), node));
                }
            }
            let resource = reference(&catalog, &l.recurso, &l.unidad, &path)?;
            let resistance = match (
                matches!(resource.modelo_red, NetworkModel::Hydraulic),
                l.resistencia_mbar,
            ) {
                (true, Some(value)) => Some(value),
                (true, None) => {
                    return Err(error(
                        "hydraulic_resistance",
                        &format!("{path}.resistencia_mbar"),
                        "el tramo hidráulico requiere resistencia_mbar",
                    ));
                }
                (false, Some(_)) => {
                    return Err(error(
                        "simple_resistance",
                        &format!("{path}.resistencia_mbar"),
                        "un tramo simple no admite resistencia_mbar",
                    ));
                }
                (false, None) => None,
            };
            let mut link = Link::new(
                &l.id,
                &l.desde,
                &l.hasta,
                &l.recurso,
                (l.capacidad_s, l.unidad.as_str()),
            )
            .loss_per_cell(l.perdida_pb)
            .active(l.activo);
            if let Some(value) = resistance {
                link = link.resistance_per_cell(value);
            }
            links.push(link);
        }
        let mut processes = Vec::new();
        let mut ids = BTreeSet::new();
        for (i, p) in self.procesos.iter().enumerate() {
            if !ids.insert(&p.id) {
                return Err(error("duplicate_id", &format!("$.procesos[{i}].id"), &p.id));
            }
            if let Some(node) = &p.nodo
                && !node_ids.contains(node.as_str())
            {
                return Err(error(
                    "unknown_node",
                    &format!("$.procesos[{i}].nodo"),
                    node,
                ));
            }
            processes.push(p.build(i, &catalog, &link_ids)?);
        }
        let mut orders = Vec::new();
        for (i, o) in self.ordenes.iter().enumerate() {
            if let Some(link) = &o.tramo
                && !link_ids.contains(link.as_str())
            {
                return Err(error(
                    "invalid_route",
                    &format!("$.ordenes[{i}].tramo"),
                    link,
                ));
            }
            orders.push(o.build(i, self.paso_s)?);
        }
        let plan = Plan::prepare_network(self.paso_s, resources, processes, nodes, links).map_err(
            |e| {
                if let Some(route) = &e.route
                    && let Some(i) = self.procesos.iter().position(|p| p.id == route.process)
                {
                    return error(
                        "invalid_route",
                        &format!("$.procesos[{i}].entradas[{}].rutas", route.input),
                        e,
                    );
                }
                if let Some(rule) = &e.rule
                    && let Some(i) = self.procesos.iter().position(|p| p.id == rule.process)
                {
                    let path = match rule.output {
                        None => format!("$.procesos[{i}].cuando"),
                        Some(j) => format!("$.procesos[{i}].salidas[{j}].formula"),
                    };
                    error("invalid_rule", &path, e)
                } else {
                    error("invalid_plan", "$", e)
                }
            },
        )?;
        Ok((plan, orders))
    }
}
