use dream_command_lib::agents::Agent;
use dream_command_lib::command_routing::{
    decide_route, RouteContext, RouteError, RouteSelection, RouteSource,
};

fn agent(id: &str, project: &str, backend: &str) -> Agent {
    Agent {
        id: id.to_string(),
        project: project.to_string(),
        name: id.to_string(),
        backend: backend.to_string(),
        model: None,
        role: "Builder".to_string(),
        orchestrator_id: None,
        profile: None,
        tool_rules: Default::default(),
    }
}

#[test]
fn selects_target_from_explicit_choice_or_the_only_registered_backend() {
    let agents = [agent("builder", "C:/project", "codex")];
    let backends = ["claude".to_string(), "codex".to_string()];
    let context = RouteContext {
        project: "C:/project",
        backends: &backends,
        agents: &agents,
    };

    let selected = decide_route(
        "  Fix the failing test  ",
        RouteSelection {
            backend: Some("codex"),
            agent_id: Some("builder"),
        },
        &context,
    )
    .unwrap();
    assert_eq!(selected.project, "C:/project");
    assert_eq!(selected.backend, "codex");
    assert_eq!(selected.agent_id.as_deref(), Some("builder"));
    assert_eq!(selected.source, RouteSource::Agent);
    assert_eq!(
        selected.prompt, "  Fix the failing test  ",
        "routing must not edit the instruction"
    );

    let by_backend = decide_route(
        "Review",
        RouteSelection {
            backend: Some("claude"),
            agent_id: None,
        },
        &context,
    )
    .unwrap();
    assert_eq!(by_backend.backend, "claude");
    assert_eq!(by_backend.agent_id, None);
    assert_eq!(by_backend.source, RouteSource::Backend);

    let sole = ["claude".to_string()];
    let one = RouteContext {
        project: "C:/project",
        backends: &sole,
        agents: &[],
    };
    let by_only_backend = decide_route("Review", RouteSelection::default(), &one).unwrap();
    assert_eq!(by_only_backend.backend, "claude");
    assert_eq!(by_only_backend.source, RouteSource::OnlyBackend);
}

#[test]
fn rejects_invalid_or_ambiguous_targets_without_a_fallback() {
    let agents = [
        agent("builder", "C:/project", "codex"),
        agent("foreign", "C:/another", "claude"),
    ];
    let backends = ["claude".to_string(), "codex".to_string()];
    let context = RouteContext {
        project: "C:/project",
        backends: &backends,
        agents: &agents,
    };

    assert_eq!(
        decide_route("  ", RouteSelection::default(), &context),
        Err(RouteError::EmptyCommand)
    );
    assert_eq!(
        decide_route("Review", RouteSelection::default(), &context),
        Err(RouteError::AmbiguousBackends(backends.to_vec()))
    );
    assert_eq!(
        decide_route(
            "Review",
            RouteSelection {
                backend: Some("unknown"),
                agent_id: None
            },
            &context
        ),
        Err(RouteError::BackendUnavailable {
            requested: "unknown".into(),
            available: backends.to_vec()
        }),
    );
    assert_eq!(
        decide_route(
            "Review",
            RouteSelection {
                backend: Some("claude"),
                agent_id: Some("builder")
            },
            &context
        ),
        Err(RouteError::BackendConflict {
            selected: "claude".into(),
            agent_backend: "codex".into()
        }),
    );
    for id in ["missing", "foreign"] {
        assert_eq!(
            decide_route(
                "Review",
                RouteSelection {
                    backend: None,
                    agent_id: Some(id)
                },
                &context
            ),
            Err(RouteError::AgentUnavailable(id.into())),
        );
    }
    let unavailable_agent_backend = ["claude".to_string()];
    let without_codex = RouteContext {
        project: "C:/project",
        backends: &unavailable_agent_backend,
        agents: &agents,
    };
    assert_eq!(
        decide_route(
            "Review",
            RouteSelection {
                backend: None,
                agent_id: Some("builder")
            },
            &without_codex
        ),
        Err(RouteError::BackendUnavailable {
            requested: "codex".into(),
            available: unavailable_agent_backend.to_vec()
        }),
    );
    let no_backends = RouteContext {
        project: "C:/project",
        backends: &[],
        agents: &[],
    };
    assert_eq!(
        decide_route("Review", RouteSelection::default(), &no_backends),
        Err(RouteError::NoBackends)
    );
    let no_project = RouteContext {
        project: " ",
        backends: &backends,
        agents: &[],
    };
    assert_eq!(
        decide_route("Review", RouteSelection::default(), &no_project),
        Err(RouteError::NoProject)
    );
}
