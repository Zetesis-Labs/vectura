//! Reuse validated processes, never their old numeric addresses. The original
//! declarations remain the reference for graphs, dependencies and expressions.
use super::*;

impl Layout {
    pub(super) fn can_reuse(&self, old: &Spec) -> bool {
        !old.processes.is_empty()
            && self.nodes.is_empty()
            && old.resources.iter().all(|r| r.upstream.is_empty())
            && old.processes.iter().all(|p| {
                p.condition
                    .iter()
                    .chain(p.outputs.iter().filter_map(|o| o.formula.as_ref()))
                    .all(|rule| rule.is_rust())
            })
    }

    pub(super) fn prepare_reusing(
        &self,
        old: &Spec,
        changed: &BTreeSet<String>,
    ) -> Result<(Plan, usize), Error> {
        let mut plan = self.prepare(Some(changed))?;
        let spec = Arc::get_mut(&mut plan.0).expect("fresh plan");
        let mut positions = vec![None; old.resources.len()];
        for (i, j) in survivors(
            old.resources.iter().map(|r| r.id.as_str()),
            spec.resources.iter().map(|r| r.id.as_str()),
        ) {
            positions[j] = Some(i);
        }
        let mut reused = 0;
        for previous in &old.processes {
            let (owner, _) = previous
                .id
                .split_once('.')
                .expect("qualified world process");
            if changed.contains(owner) {
                continue;
            }
            let mut p = previous.clone();
            for d in &mut p.inputs {
                d.slot = positions[d.slot]
                    .ok_or_else(|| Error::new(format!("removed input {}", d.id)))?;
            }
            for output in &mut p.outputs {
                output.slot = positions[output.slot]
                    .ok_or_else(|| Error::new(format!("removed output {}", output.id)))?;
            }
            for rule in p
                .condition
                .iter_mut()
                .chain(p.outputs.iter_mut().filter_map(|o| o.formula.as_mut()))
            {
                rule.reindex(&positions)?;
            }
            spec.processes.push(p);
            reused += 1;
        }
        // The scopes of edited and unchanged instances are disjoint, but they
        // can compete for the same supply and must use the same policy.
        spec.processes.sort_by(|a, b| a.id.cmp(&b.id));
        let mut policies = vec![None; spec.resources.len()];
        for p in &spec.processes {
            for d in &p.inputs {
                d.check_policy(&mut policies, p.proportional)?;
            }
        }
        Ok((plan, reused))
    }
}

impl Instance {
    pub(super) fn retain_resources(
        &self,
        catalog: &BTreeMap<String, &str>,
        resources: &mut Vec<Resource>,
    ) -> Result<(), Error> {
        // A surviving port may name a removed store even when no recipe
        // currently reads it. Ids are never recycled, so units are stable.
        for (port, target) in &self.connections {
            if !catalog.contains_key(target) {
                return Err(Error::new(format!(
                    "{}: port {port} lost target {target}",
                    self.id
                )));
            }
        }
        // Read raw declarations so per-second limits are scaled only once.
        for mut r in self.template.0.resources.iter().cloned() {
            r.id = self.local(&r.id);
            resources.push(r);
        }
        Ok(())
    }
}
