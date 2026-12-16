use super::*;
use std::cmp::Reverse;

/// Accumulated entitlement in units of 1 / total_demand. Reset when a
/// participant finishes and the denominator changes. Integer-only arithmetic.
pub(super) fn share(
    demands: &[(usize, u64)],
    available: u64,
    next: &mut [Progress],
    shares: &mut [u64],
) -> Result<(), Error> {
    let total: u128 = demands.iter().map(|&(_, q)| u128::from(q)).sum();
    let denominator =
        i128::try_from(total).map_err(|_| Error::new("share denominator overflow"))?;
    let budget = total.min(u128::from(available));
    let mut left = budget;
    let mut ranks = Vec::with_capacity(demands.len());
    for &(j, q) in demands {
        let numerator = budget * u128::from(q);
        let base = numerator / total;
        shares[j] = base as u64;
        left -= base;
        let progress = &mut next[j];
        if progress.denominator != denominator {
            progress.denominator = denominator;
            progress.credit = 0;
        }
        progress.credit = progress
            .credit
            .checked_add((numerator % total) as i128)
            .ok_or_else(|| Error::new("share credit overflow"))?;
        ranks.push((Reverse(progress.credit), j));
    }
    ranks.sort_unstable();
    for (_, j) in ranks.into_iter().take(left as usize) {
        shares[j] += 1;
        next[j].credit = next[j]
            .credit
            .checked_sub(denominator)
            .ok_or_else(|| Error::new("share debit overflow"))?;
    }
    Ok(())
}

pub(super) struct Proposal {
    pub id: usize,
    pub first: bool,
    pub finish: bool,
    // Keep diagnostic strings out of the sorted proposal array. Only a
    // failed service condition needs storage for a block at this stage.
    pub blocked: Option<Box<Block>>,
}

pub(super) struct View<'a> {
    pub spec: &'a Spec,
    pub services: &'a [supply::Service],
    pub pressure: &'a [Pressure],
    pub progress: &'a [Progress],
}

impl View<'_> {
    // All workers see exactly the same conditions. A proposal does not reserve anything.
    fn propose(&self, id: usize) -> Option<Proposal> {
        let p = &self.spec.processes[id];
        let progress = &self.progress[id];
        if !p.repeat && progress.completed > 0 {
            return None;
        }
        let first = progress.steps.is_multiple_of(p.duration);
        let finish = (progress.steps + 1).is_multiple_of(p.duration);
        let blocked = p.inputs.iter().filter(|d| first || !d.batch).find_map(|d| {
            if let Some(source) = self.services[d.slot].cause {
                return Some(Block::Unavailable {
                    resource: d.id.clone(),
                    cause: self.spec.resources[source].id.clone(),
                });
            }
            if let (Some(required), Pressure::Measured(actual)) =
                (d.pressure, self.pressure[d.slot])
                && actual < required
            {
                return Some(Block::Pressure {
                    resource: d.id.clone(),
                    required,
                    actual,
                });
            }
            None
        });
        Some(Proposal {
            id,
            first,
            finish,
            blocked: blocked.map(Box::new),
        })
    }

    pub fn proposals(&self, workers: usize) -> Result<Vec<Proposal>, Error> {
        let count = self.spec.processes.len();
        let collect = |range: std::ops::Range<usize>| {
            range.filter_map(|i| self.propose(i)).collect::<Vec<_>>()
        };
        if workers == 1 || count < 2 {
            return Ok(collect(0..count));
        }
        let chunk = count.div_ceil(workers);
        std::thread::scope(|scope| {
            let mut tasks = Vec::new();
            for start in (0..count).step_by(chunk) {
                let end = (start + chunk).min(count);
                let handle = std::thread::Builder::new()
                    .spawn_scoped(scope, move || collect(start..end))
                    .map_err(|e| Error::new(format!("proposal worker: {e}")))?;
                tasks.push(handle);
            }
            let mut output = Vec::with_capacity(count);
            for task in tasks {
                output.extend(
                    task.join()
                        .map_err(|_| Error::new("proposal worker panicked"))?,
                );
            }
            Ok(output)
        })
    }
}
