//! A dependency gates delivery. It is not a debit on the upstream resource.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Schedule {
    order: Vec<usize>,
    parents: Vec<Vec<usize>>,
}

impl Schedule {
    pub fn prepare(resources: &[Resource], index: &BTreeMap<String, usize>) -> Result<Self, Error> {
        let mut parents = vec![Vec::new(); resources.len()];
        let mut children = vec![Vec::new(); resources.len()];
        for (i, r) in resources.iter().enumerate() {
            for id in &r.upstream {
                let Some(&j) = index.get(id).filter(|&&j| resources[j].capacity.is_none()) else {
                    return Err(Error::new(format!(
                        "{}: expected upstream supply {id}",
                        r.id
                    )));
                };
                parents[i].push(j);
                children[j].push(i);
            }
        }
        let mut remaining = parents.iter().map(Vec::len).collect::<Vec<_>>();
        let mut order = (0..resources.len())
            .filter(|&i| remaining[i] == 0)
            .collect::<Vec<_>>();
        let mut cursor = 0;
        while cursor < order.len() {
            for &child in &children[order[cursor]] {
                remaining[child] -= 1;
                if remaining[child] == 0 {
                    order.push(child)
                }
            }
            cursor += 1;
        }
        if let Some(mut i) = remaining.iter().position(|&n| n > 0) {
            let mut seen = BTreeMap::new();
            let mut path = Vec::new();
            while seen.insert(i, path.len()).is_none() {
                path.push(resources[i].id.as_str());
                i = *parents[i]
                    .iter()
                    .find(|&&j| remaining[j] > 0)
                    .expect("a pending parent");
            }
            path.push(&resources[i].id);
            return Err(Error::new(format!(
                "instantaneous supply cycle: {}",
                path.join(" -> ")
            )));
        }
        Ok(Self { order, parents })
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Service {
    pub cause: Option<usize>,
    pub limit: u64,
}

pub(super) struct Cache {
    pub service: Vec<Service>,
    changed: Vec<bool>,
    pub cold: bool,
}
impl Cache {
    pub fn new(len: usize) -> Self {
        Self {
            service: vec![Service::default(); len],
            changed: vec![false; len],
            cold: true,
        }
    }

    pub fn update(
        &mut self,
        plan: &Spec,
        tick: u64,
        balances: &[u64],
        changes: &[(usize, Change)],
    ) -> Result<u64, Error> {
        self.changed.fill(false);
        for (i, change) in changes {
            if !matches!(change, Change::Link(_)) {
                self.changed[*i] = true;
            }
        }
        let mut reviews = 0;
        for &i in &plan.schedule.order {
            let resource = &plan.resources[i];
            let parents = &plan.schedule.parents[i];
            if !(self.cold
                || self.changed[i]
                || tick.is_multiple_of(resource.period)
                || parents.iter().any(|&j| self.changed[j]))
            {
                continue;
            }
            let rate = if resource.capacity.is_none() {
                let nominal = balances[i];
                let per_second = if let Some(model) = &resource.model {
                    let sample = SupplySample {
                        window_start: (tick - tick % resource.period) * plan.step,
                        rate: nominal,
                    };
                    model.evaluate(sample).map_err(|why| {
                        Error::new(format!("{} at {}: {why}", resource.id, tick * plan.step))
                    })?
                } else {
                    nominal
                };
                per_second
                    .checked_mul(plan.step)
                    .ok_or_else(|| Error::new(format!("{}: supply overflow", resource.id)))?
            } else {
                u64::MAX
            };
            let limit = rate.min(resource.limit.unwrap_or(u64::MAX));
            let cause = parents.iter().find_map(|&j| {
                self.service[j]
                    .cause
                    .or_else(|| (self.service[j].limit == 0).then_some(j))
            });
            let new = Service {
                cause,
                limit: if cause.is_some() { 0 } else { limit },
            };
            self.changed[i] =
                self.service[i].limit != new.limit || self.service[i].cause != new.cause;
            self.service[i] = new;
            reviews += 1;
        }
        self.cold = false;
        Ok(reviews)
    }
}
