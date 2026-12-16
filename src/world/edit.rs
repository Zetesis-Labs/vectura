use super::*;

/// Replace one existing port's target and its instance-specific route list.
#[derive(Clone, Debug)]
pub struct Reconnect {
    pub(super) instance: String,
    pub(super) port: String,
    pub(super) target: String,
    pub(super) routes: Vec<Vec<String>>,
}
impl Reconnect {
    pub fn new(instance: &str, port: &str, target: &str) -> Self {
        Self {
            instance: instance.into(),
            port: port.into(),
            target: target.into(),
            routes: vec![],
        }
    }

    /// Append one preferred route through existing links.
    pub fn via<'a>(mut self, path: impl IntoIterator<Item = &'a str>) -> Self {
        self.routes
            .push(path.into_iter().map(String::from).collect());
        self
    }
    fn apply(self, layout: &mut Layout) -> Result<(), Error> {
        let instance = layout
            .instances
            .get_mut(&self.instance)
            .ok_or_else(|| Error::new(format!("unknown instance {}", self.instance)))?;
        let instance = Arc::make_mut(instance);
        let (_, target) = instance
            .connections
            .iter_mut()
            .find(|(name, _)| name == &self.port)
            .ok_or_else(|| Error::new(format!("{}: unknown port {}", self.instance, self.port)))?;
        *target = self.target;
        // An empty replacement clears even a route inherited from the archetype.
        instance.routes.insert(
            self.port,
            PortRoutes {
                paths: self.routes,
                replace_template: true,
            },
        );
        Ok(())
    }
}

/// One atomic request between steps. Builder order does not determine settlement.
#[derive(Clone, Debug, Default)]
pub struct Edit {
    pub(super) add: Vec<Instance>,
    pub(super) remove: Vec<String>,
    pub(super) reconnect: Vec<Reconnect>,
    pub(super) transfers: Vec<(String, String)>,
}
impl Edit {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn insert(mut self, instance: Instance) -> Self {
        self.add.push(instance);
        self
    }
    pub fn remove(mut self, id: &str) -> Self {
        self.remove.push(id.into());
        self
    }
    /// Move the full contents of a retiring store, without running a process.
    pub fn transfer(mut self, from: &str, to: &str) -> Self {
        self.transfers.push((from.into(), to.into()));
        self
    }
    pub fn reconnect(mut self, connection: Reconnect) -> Self {
        self.reconnect.push(connection);
        self
    }
}

/// One inventory movement at the edit boundary, separate from production and consumption.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub from: String,
    pub to: String,
    pub unit: String,
    pub amount: u64,
}

#[derive(Clone, Debug)]
pub struct EditReport {
    /// Number of existing processes retained with updated resource positions.
    pub reused_processes: usize,
    pub transfers: Vec<Transfer>,
    pub at: u64,
    pub world: World,
}

impl Instance {
    fn retire(
        &self,
        state: &State,
        moves: &mut BTreeMap<String, String>,
        transfers: &mut Vec<Transfer>,
    ) -> Result<(), Error> {
        for resource in &self.template.0.resources {
            let name = self.local(&resource.id);
            let Some(amount) = state.stock(&name) else {
                continue;
            };
            if let Some(to) = moves.remove(&name) {
                transfers.push(Transfer {
                    from: name,
                    to,
                    unit: resource.unit.clone(),
                    amount,
                });
            } else if amount != 0 {
                return Err(Error::new(format!("{name}: nonempty stock")));
            }
        }
        for process in &self.template.0.processes {
            let name = self.local(&process.id);
            let progress = state.process(&name).expect("bound process");
            if !progress.steps.is_multiple_of(process.duration) {
                return Err(Error::new(format!("{name}: unfinished cycle")));
            }
        }

        Ok(())
    }
}

impl World {
    /// Apply a structural transaction at the current time, without ticking.
    /// Retired ids are never reused in this history.
    pub fn change(
        &self,
        add: impl IntoIterator<Item = Instance>,
        remove: &[&str],
    ) -> Result<Self, Error> {
        let edit = Edit {
            add: add.into_iter().collect(),
            remove: remove.iter().map(|s| s.to_string()).collect(),
            ..Edit::new()
        };
        Ok(self.edit(edit)?.world)
    }

    /// Commit all changes together, reusing prepared processes when possible.
    pub fn edit(&self, edit: Edit) -> Result<EditReport, Error> {
        self.apply_edit(edit, true)
    }
    /// Reference path. Revalidate and prepare every declaration from scratch.
    pub fn edit_full(&self, edit: Edit) -> Result<EditReport, Error> {
        self.apply_edit(edit, false)
    }
    fn apply_edit(&self, edit: Edit, reuse: bool) -> Result<EditReport, Error> {
        let mut changed = BTreeSet::new();
        let mut layout = (*self.layout).clone();
        let mut moves = BTreeMap::new();
        for (from, to) in edit.transfers {
            if moves.insert(from.clone(), to).is_some() {
                return Err(Error::new(format!("{from}: duplicate transfer")));
            }
        }
        let mut transfers = Vec::new();
        for id in edit.remove {
            let instance = layout
                .instances
                .remove(&id)
                .ok_or_else(|| Error::new(format!("unknown instance {id}")))?;
            instance.retire(&self.state, &mut moves, &mut transfers)?;
            changed.insert(id.clone());
            layout.retired.insert(id);
        }
        if let Some(from) = moves.keys().next() {
            return Err(Error::new(format!("{from}: expected a retiring store")));
        }
        let mut rewired = BTreeSet::new();
        for change in edit.reconnect {
            if !rewired.insert((change.instance.clone(), change.port.clone())) {
                return Err(Error::new(format!(
                    "{}: duplicate reconnection of {}",
                    change.instance, change.port
                )));
            }
            changed.insert(change.instance.clone());
            change.apply(&mut layout)?;
        }
        for instance in edit.add {
            let id = &instance.id;
            if layout.retired.contains(id) || layout.instances.contains_key(id) {
                return Err(Error::new(format!("duplicate or retired instance {id}")));
            }
            changed.insert(id.clone());
            layout.instances.insert(id.clone(), Arc::new(instance));
        }
        let previous = &self.state.spec;
        let (plan, reused_processes) = if reuse && layout.can_reuse(previous) {
            layout.prepare_reusing(previous, &changed)?
        } else {
            (layout.prepare(None)?, 0)
        };
        let mut state = migrate(&self.state, plan);
        transfers.sort_unstable_by(|a, b| a.from.cmp(&b.from));
        for transfer in &transfers {
            transfer.deposit(&mut state)?;
        }
        Ok(EditReport {
            transfers,
            reused_processes,
            at: self.state.time,
            world: World {
                layout: Arc::new(layout),
                state,
            },
        })
    }
}

impl Transfer {
    fn deposit(&self, state: &mut State) -> Result<(), Error> {
        let to = &self.to;
        let &i = state
            .spec
            .index
            .get(to)
            .ok_or_else(|| Error::new(format!("unknown destination {to}")))?;
        let target = &state.spec.resources[i];
        let capacity = target
            .capacity
            .filter(|_| target.unit == self.unit)
            .ok_or_else(|| Error::new(format!("{to}: expected a store in {}", self.unit)))?;
        state.balances[i] = state.balances[i]
            .checked_add(self.amount)
            .filter(|&n| n <= capacity)
            .ok_or_else(|| Error::new(format!("{to}: insufficient storage capacity")))?;
        Ok(())
    }
}
