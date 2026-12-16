use motor_gestion::{Plan, Pressure, Process, Read, Resource};

fn enabled(time: u64, values: [u64; 2]) -> Result<bool, &'static str> {
    Ok(time >= 1 && values[0] >= 2 && values[1] >= 3)
}

fn yield_amount(_time: u64, base: u64, values: [u64; 1]) -> Result<u64, &'static str> {
    base.checked_add(values[0]).ok_or("overflow")
}

#[test]
fn rust_rules_read_snapshot_and_skip_postbuild() {
    let plan = Plan::prepare(
        1,
        vec![
            Resource::stock("water", 2, 10).pressure(Pressure::Measured(3)),
            Resource::stock("product", 0, 20),
        ],
        vec![
            Process::new("fill", 1)
                .when_rust([Read::stock("water"), Read::pressure("water")], enabled)
                .produces_rust("product", 1, [Read::stock("water")], yield_amount),
        ],
    )
    .unwrap();
    assert!(plan.native_expressions().is_empty());
    let run = plan.advance(&plan.start(), 2, &[]).unwrap();
    assert_eq!(run.state.stock("product"), Some(3));
}

#[test]
fn rust_rule_references_are_validated_at_prepare() {
    let resources = || {
        vec![
            Resource::stock("water", 2, 10),
            Resource::supply("power", 4),
        ]
    };
    for (read, expected) in [
        (Read::stock("missing"), "missing"),
        (Read::stock("power"), "power"),
        (Read::pressure("water"), "water"),
    ] {
        let error = Plan::prepare(
            1,
            resources(),
            vec![Process::new("p", 1).when_rust([read], |_, _| Ok(true))],
        )
        .unwrap_err();
        assert!(error.message.contains(expected), "{}", error.message);
        assert_eq!(error.rule.unwrap().process, "p");
    }
}

#[test]
fn rust_rule_matches_expression_evaluator() {
    let resources = || {
        vec![
            Resource::stock("water", 2, 10).pressure(Pressure::Measured(3)),
            Resource::stock("product", 0, 20),
        ]
    };
    let rust = Plan::prepare(
        1,
        resources(),
        vec![
            Process::new("fill", 1)
                .when_rust([Read::stock("water"), Read::pressure("water")], enabled)
                .produces_rust("product", 1, [Read::stock("water")], yield_amount),
        ],
    )
    .unwrap();
    let interpreted = Plan::prepare(
        1,
        resources(),
        vec![
            Process::new("fill", 1)
                .when("tiempo_s >= 1 && stock(\"water\") >= 2 && presion(\"water\") >= 3")
                .produces_with("product", 1, "base + stock(\"water\")"),
        ],
    )
    .unwrap();
    assert_eq!(
        rust.advance(&rust.start(), 2, &[]).unwrap().events,
        interpreted
            .advance(&interpreted.start(), 2, &[])
            .unwrap()
            .events
    );
}
