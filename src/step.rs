use super::*;
use allocation::{Proposal, View};

/// Scratch balances are private to the step. Withdrawals never increase output
/// capacity here, nor do new products appear in the amounts available for input.
struct Budget {
    available: Vec<u64>,
    free: Vec<u64>,
    flow_limited: Vec<bool>,
}
impl Budget {
    fn new(spec: &Spec, balances: &[u64], services: &[supply::Service]) -> Self {
        let mut available = Vec::with_capacity(balances.len());
        let mut free = Vec::with_capacity(balances.len());
        let mut flow_limited = Vec::with_capacity(balances.len());
        for (i, r) in spec.resources.iter().enumerate() {
            let limit = services[i].limit;
            flow_limited.push(if r.capacity.is_some() {
                balances[i] > limit
            } else {
                r.limit.is_some_and(|cap| limit == cap)
            });
            available.push(if r.capacity.is_some() {
                limit.min(balances[i])
            } else {
                limit
            });
            free.push(r.capacity.map_or(0, |c| c - balances[i]));
        }
        Self {
            available,
            free,
            flow_limited,
        }
    }

    fn input_block<const ROUTED: bool>(
        &self,
        p: &Process,
        proposal: &Proposal,
        transport: &mut network::Transport<'_>,
        links: &[LinkState],
    ) -> Option<Block> {
        for d in p.inputs.iter().filter(|d| proposal.first || !d.batch) {
            let available = self.available[d.slot];
            let limited = self.flow_limited[d.slot];
            if ROUTED && d.routes.is_some() {
                if let Err(reason) = transport.choose(d, links, available, limited) {
                    return Some(reason);
                }
            } else if available < d.amount.atoms {
                return Some(d.shortfall(d.amount.atoms, available, limited));
            }
        }
        None
    }
}

// Reuse a single scratch buffer across processes. Capacity checks and credits
// must use exactly the same computed quantity, including for mixed outputs.
#[derive(Default)]
struct Products(Vec<u64>);
impl Products {
    fn amount(&self, i: usize, output: &Output) -> u64 {
        self.0.get(i).copied().unwrap_or(output.quantity.atoms)
    }
    fn reserve_check(
        &mut self,
        p: &Process,
        free: &[u64],
        view: RuleInput<'_>,
    ) -> Result<Option<Block>, Error> {
        self.0.clear();
        for (n, output) in p.outputs.iter().enumerate() {
            let base = output.quantity.atoms;
            let amount = if let Some(formula) = &output.formula {
                formula.eval(RuleInput { base, ..view }).map_err(|why| {
                    Error::new(format!(
                        "{}: formula {} at {}: {why}",
                        p.id, output.id, view.time
                    ))
                    .at_rule(&p.id, Some(n))
                })?
            } else {
                base
            };
            if p.dynamic {
                self.0.push(amount);
            }
            let room = free[output.slot];
            if amount > room {
                return Ok(Some(Block::OutputFull {
                    resource: output.id.clone(),
                    required: amount,
                    free: room,
                }));
            }
        }
        Ok(None)
    }
}

impl Spec {
    // Specialize once per step so a world without links never enters the
    // transport path in the inner loop.
    pub(super) fn tick<const ROUTED: bool, const TRACE: bool>(
        &self,
        report: &mut Report,
        changes: impl Iterator<Item = (usize, Change)>,
        cache: &mut supply::Cache,
        options: RunOptions,
    ) -> Result<(), Error> {
        let state = &mut report.state;
        let mut balances = state.balances.clone();
        let mut totals = state.totals.clone();
        let mut pressure = state.pressure.clone();
        let mut links = state.links.clone();
        let changes: Vec<_> = changes.collect();
        for &(i, ref change) in &changes {
            match *change {
                Change::Link(active) => links[i].active = active,
                Change::Supply(ref rate) => balances[i] = rate.atoms,
                Change::Pressure(value) => pressure[i] = Pressure::Measured(value),
            }
        }
        let mut transport = network::Transport::new(&self.network, &pressure, self.step);
        cache.cold |= options.refresh_all;
        report.reviews +=
            u128::from(cache.update(self, state.time / self.step, &balances, &changes)?);
        let mut budget = Budget::new(self, &balances, &cache.service);
        // Orders may update pressures and rates. Stock quantities are still
        // those at the start of the step, regardless of earlier allocations.
        let snapshot = RuleInput {
            time: state.time,
            base: 0,
            balances: &state.balances,
            pressures: &pressure,
        };
        let view = View {
            spec: self,
            services: &cache.service,
            pressure: &pressure,
            progress: &state.progress,
        };
        let mut proposals = view.proposals(options.workers)?;
        let mut next = state.progress.clone();
        let start = report.events.len();
        let mut groups = BTreeMap::<usize, Vec<(usize, u64)>>::new();
        for item in &proposals {
            let p = &self.processes[item.id];
            if p.proportional {
                let d = &p.inputs[0];
                groups
                    .entry(d.slot)
                    .or_default()
                    .push((item.id, d.amount.atoms));
            }
        }
        let mut shares = vec![0; self.processes.len()];
        for (slot, demands) in groups {
            allocation::share(&demands, budget.available[slot], &mut next, &mut shares)?;
        }
        proposals.sort_unstable_by_key(|item| {
            (std::cmp::Reverse(state.progress[item.id].waiting), item.id)
        });
        let mut products = Products::default();
        for mut item in proposals {
            let j = item.id;
            let p = &self.processes[j];
            let progress = &mut next[j];
            let mut consumed = BTreeMap::new();
            let mut produced = BTreeMap::new();
            let mut deliveries = BTreeMap::new();
            if ROUTED {
                transport.begin();
            }
            let partial = p.proportional;
            let mut block = item.blocked.take().map(|b| *b);
            if let Some(condition) = &p.condition
                && condition.eval(snapshot).map_err(|why| {
                    Error::new(format!("{}: cuando at {}: {why}", p.id, snapshot.time))
                        .at_rule(&p.id, None)
                })? == 0
            {
                block = Some(Block::ConditionFalse);
            }
            if block.is_none() {
                if partial {
                    let d = &p.inputs[0];
                    if shares[j] == 0 {
                        block = Some(Block::Insufficient {
                            resource: d.id.clone(),
                            needed: d.amount.atoms,
                            available: 0,
                        })
                    }
                } else {
                    block = budget.input_block::<ROUTED>(p, &item, &mut transport, &links);
                    if block.is_none() && item.finish {
                        block = products.reserve_check(p, &budget.free, snapshot)?;
                    }
                }
            }
            if block.is_none() {
                if ROUTED {
                    transport.commit(&mut links);
                }
                let mut routed = 0;
                for d in p.inputs.iter().filter(|d| item.first || !d.batch) {
                    let amount = if ROUTED && d.routes.is_some() {
                        let gross = transport.delivery(routed, d, TRACE, &mut deliveries);
                        routed += 1;
                        totals[d.slot].lost += u128::from(gross - d.amount.atoms);
                        gross
                    } else if partial {
                        shares[j]
                    } else {
                        d.amount.atoms
                    };
                    budget.available[d.slot] -= amount;
                    totals[d.slot].consumed += u128::from(amount);
                    if self.resources[d.slot].capacity.is_some() {
                        balances[d.slot] -= amount;
                    }
                    if TRACE {
                        consumed.insert(d.id.clone(), amount);
                    }
                }
                if item.finish {
                    for (n, output) in p.outputs.iter().enumerate() {
                        let i = output.slot;
                        let id = &output.id;
                        let amount = products.amount(n, output);
                        balances[i] += amount;
                        totals[i].produced += u128::from(amount);
                        budget.free[i] -= amount;
                        if TRACE {
                            produced.insert(id.clone(), amount);
                        }
                    }
                }
            }
            // Divisible demands represent observation windows, including dry intervals.
            if partial || block.is_none() {
                progress.steps += 1;
                if item.finish {
                    progress.completed += 1;
                }
                progress.waiting = 0;
            } else {
                progress.waiting = progress.waiting.checked_add(1).ok_or_else(|| {
                    Error::new(format!("{}: waiting overflow at {}", p.id, state.time))
                })?;
            }
            progress.shortage =
                if block.is_some() || (partial && shares[j] < p.inputs[0].amount.atoms) {
                    progress.shortage + 1
                } else {
                    0
                };
            if TRACE {
                report.events.push(Event {
                    at: state.time,
                    process: p.id.clone(),
                    block,
                    deliveries,
                    consumed,
                    produced,
                });
            }
        }
        if TRACE {
            if ROUTED {
                transport.finish_trace(&mut report.events[start..], self);
            }
            report.events[start..].sort_unstable_by(|a, b| a.process.cmp(&b.process));
        }
        state.links = links;
        state.progress = next;
        state.pressure = pressure;
        state.totals = totals;
        state.balances = balances;
        state.time += self.step;
        Ok(())
    }
}
