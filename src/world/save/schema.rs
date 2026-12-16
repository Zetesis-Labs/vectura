//! Stable description of the declarations supplied by the game. Function
//! bodies are identified by the game revision, never by process-local addresses.
use super::*;

pub(super) fn signature(catalog: &Catalog) -> u64 {
    let map = &catalog.base;
    let mut writer = Writer::default();
    writer.num(map.step);
    writer.resources(&map.resources);
    writer.count(map.nodes.len());
    for node in &map.nodes {
        writer.string(&node.id);
        writer.num(node.x as u64);
        writer.num(node.y as u64);
    }
    writer.count(map.links.len());
    for link in &map.links {
        writer.string(&link.id);
        writer.string(&link.from);
        writer.string(&link.to);
        writer.string(&link.resource);
        writer.quantity(&link.capacity);
        writer.num(link.loss);
        writer.optional(link.resistance);
        writer.flag(link.enabled);
    }
    writer.count(catalog.types.len());
    for (name, archetype) in &catalog.types {
        let template = &archetype.0;
        writer.string(name);
        writer.pairs(&template.ports);
        writer.resources(&template.resources);
        writer.count(template.processes.len());
        for process in &template.processes {
            writer.string(&process.id);
            writer.node(&process.node);
            writer.num(process.duration);
            writer.num(process.waiting);
            writer.flag(process.proportional);
            writer.flag(process.repeat);
            writer.rule(process.condition.as_deref());
            writer.count(process.inputs.len());
            for demand in &process.inputs {
                writer.string(&demand.id);
                writer.quantity(&demand.amount);
                writer.flag(demand.batch);
                writer.optional(demand.pressure);
                writer.flag(demand.routes.is_some());
                if let Some(paths) = &demand.routes {
                    writer.paths(&paths.declared);
                }
            }
            writer.count(process.outputs.len());
            for output in &process.outputs {
                writer.string(&output.id);
                writer.quantity(&output.quantity);
                writer.rule(output.formula.as_deref());
            }
        }
    }
    writer.checksum()
}

impl Writer {
    fn optional(&mut self, n: Option<u64>) {
        self.flag(n.is_some());
        if let Some(n) = n {
            self.num(n);
        }
    }
    fn quantity(&mut self, quantity: &Quantity) {
        self.num(quantity.atoms);
        self.string(&quantity.unit);
    }
    fn resources(&mut self, resources: &[Resource]) {
        self.count(resources.len());
        for resource in resources {
            self.string(&resource.id);
            self.string(&resource.unit);
            self.node(&resource.node);
            self.flag(resource.hydraulic);
            self.num(resource.initial);
            self.optional(resource.capacity);
            match resource.pressure {
                Pressure::Unknown => self.tag(0),
                Pressure::Measured(n) => {
                    self.tag(1);
                    self.num(n);
                }
                Pressure::Guaranteed(n) => {
                    self.tag(2);
                    self.num(n);
                }
            }
            self.num(resource.period);
            self.optional(resource.limit);
            self.strings(&resource.upstream);
            self.flag(resource.model.is_some());
        }
    }
    fn rule(&mut self, rule: Option<&Rule>) {
        let Some(rule) = rule else {
            self.tag(0);
            return;
        };
        let (text, reads) = rule.declaration();
        if let Some(reads) = reads {
            self.tag(1);
            self.count(reads.len());
            for read in reads {
                match read {
                    Read::Stock(id) => {
                        self.tag(0);
                        self.string(id);
                    }
                    Read::Pressure(id) => {
                        self.tag(1);
                        self.string(id);
                    }
                }
            }
        } else {
            self.tag(2);
            self.string(text);
        }
    }
}
