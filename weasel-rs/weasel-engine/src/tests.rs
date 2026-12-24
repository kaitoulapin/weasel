use std::fs;

use crate::{
    EngineState, KeyEvent, ServiceState, SessionCommand as Command, StartupOptions,
    dispatch_session, initialize_service,
    presentation::{
        SchemaChange,
        theme::{self, Icon, Layer},
    },
    response::assembly::{self, Options, PreeditMode},
    stop_service,
};
use rime_api::Traits;

fn fixture() -> (tempfile::TempDir, Traits) {
    let root = tempfile::tempdir().unwrap();
    for name in ["shared", "user", "log"] {
        fs::create_dir(root.path().join(name)).unwrap();
    }
    for (name, data) in [
        ("default.yaml", include_str!("../testdata/default.yaml")),
        (
            "fixture.schema.yaml",
            include_str!("../testdata/fixture.schema.yaml"),
        ),
        (
            "fixture.dict.yaml",
            include_str!("../testdata/fixture.dict.yaml"),
        ),
        ("weasel.yaml", include_str!("../testdata/weasel.yaml")),
    ] {
        fs::write(root.path().join("shared").join(name), data).unwrap();
    }
    let mut traits = Traits::new();
    traits
        .set_shared_data_dir(root.path().join("shared").to_str().unwrap())
        .unwrap();
    traits
        .set_user_data_dir(root.path().join("user").to_str().unwrap())
        .unwrap();
    traits
        .set_log_dir(root.path().join("log").to_str().unwrap())
        .unwrap();
    traits.set_distribution_name("Weasel Rust test").unwrap();
    traits.set_distribution_code_name("weasel-test").unwrap();
    traits.set_distribution_version("1.0").unwrap();
    traits.set_app_name("rime.weasel.test").unwrap();
    (root, traits)
}

fn initialize(
    state: &mut EngineState,
    blocked: bool,
    dark: bool,
    render: bool,
    layers: &mut Vec<(Layer, String)>,
) -> ServiceState {
    initialize_service(
        &mut state.engine,
        &mut state.registry,
        &mut state.policy,
        &mut state.presentation,
        StartupOptions {
            deployer_running: blocked,
            resume_only: false,
            render,
            dark,
        },
        |_, layer, name| {
            layers.push((layer, name.to_string_lossy().into_owned()));
            true
        },
    )
    .state
}

fn press(state: &mut EngineState, id: u32, code: u16) {
    let plan = dispatch_session(
        &state.engine,
        &mut state.registry,
        id,
        Command::Key(KeyEvent { code, modifiers: 0 }),
    );
    assert!(plan.handled());
    assert_eq!(plan.native_effects().bits(), 3);
    plan.finish_activation(&mut state.registry);
}

#[test]
fn real_runtime_sessions_policy_style_response_and_teardown() {
    // Only one real runtime in this test executable, with a disposable profile.
    let (root, traits) = fixture();
    let mut state = EngineState::prepare(traits, 42).unwrap();
    let mut layers = Vec::new();
    assert_eq!(
        initialize(&mut state, true, false, true, &mut layers),
        ServiceState::DeployerRunning
    );
    assert_eq!(
        initialize(&mut state, false, true, true, &mut layers),
        ServiceState::MaintenanceFinished
    );
    // Weasel normally deploys its frontend YAML through config-cli. Seed the
    // isolated deployed config here without calling a foreign API table.
    fs::create_dir_all(root.path().join("user/build")).unwrap();
    fs::copy(
        root.path().join("shared/weasel.yaml"),
        root.path().join("user/build/weasel.yaml"),
    )
    .unwrap();
    assert_eq!(
        initialize(&mut state, false, true, true, &mut layers),
        ServiceState::Ready
    );
    assert!(layers.contains(&(Layer::Base, String::new())));
    assert!(layers.contains(&(Layer::Colors, "global_dark".into())));
    let engine = &state.engine;
    {
        let runtime = engine.runtime().unwrap();
        // Compatibility fallback works for an older installation without a
        // deployed Rabbit file. The distinct default confirms the source.
        let frontend = crate::presentation::theme::open_frontend(runtime)
            .unwrap()
            .unwrap();
        assert_eq!(
            frontend
                .string("style/color_scheme_dark")
                .unwrap()
                .as_deref(),
            Some("global_dark")
        );
        fs::copy(
            root.path().join("shared/weasel.yaml"),
            root.path().join("user/build/rabbit.yaml"),
        )
        .unwrap();
        fs::write(
            root.path().join("user/build/rabbit.yaml"),
            fs::read_to_string(root.path().join("shared/weasel.yaml"))
                .unwrap()
                .replace("font_point: 17", "font_point: 25"),
        )
        .unwrap();
        let rabbit = crate::presentation::theme::open_frontend(runtime)
            .unwrap()
            .unwrap();
        assert_eq!(rabbit.integer("style/font_point").unwrap(), Some(25));
        let config = runtime.open_config_cstr(c"default").unwrap().unwrap();
        assert_eq!(config.boolean_cstr(c"fixture/enabled").unwrap(), Some(true));
        assert_eq!(config.integer_cstr(c"fixture/number").unwrap(), Some(-42));
        assert_eq!(
            config.map_entries("fixture/nested").unwrap().unwrap().len(),
            2
        );
        assert_eq!(
            config.list_entries("fixture/items").unwrap().unwrap().len(),
            2
        );
        let mut text = [0u8; 128];
        assert!(config.string_into(c"fixture/text", &mut text).unwrap());
        assert!(config.is_map_cstr(c"fixture/empty_map").unwrap());
    }
    let first = state.registry.create(engine).unwrap().get();
    let second = state.registry.create(engine).unwrap().get();
    state.registry.set_active(first);
    let unpublished = state.registry.create(engine).unwrap();
    let orphan = state.registry.lookup(unpublished.get());
    assert!(engine.find(orphan));
    state.registry.set_active(unpublished.get());
    state
        .registry
        .discard_unpublished(engine, unpublished, first);
    assert_eq!(state.registry.active(), first);
    assert_eq!(state.registry.lookup(unpublished.get()), 0);
    assert!(!engine.find(orphan));
    state.registry.set_active(0);

    let a = state.registry.lookup(first);
    let b = state.registry.lookup(second);
    assert_ne!(a, 0);
    assert_ne!(b, 0);
    assert_ne!(a, b);
    assert!(engine.select_schema(a, c"fixture"));
    assert!(engine.select_schema(b, c"fixture"));
    // State labels are captured from the live runtime when options change.
    engine.set_option(a, c"ascii_mode", false);
    engine.take_notification();
    for (enabled, value, label) in [
        (true, c"ascii_mode", c"ASCII"),
        (false, c"!ascii_mode", c"Local"),
    ] {
        engine.set_option(a, c"ascii_mode", enabled);
        let event = engine.take_notification().expect("option notification");
        assert_eq!(event.kind.as_c_str(), c"option");
        assert_eq!(event.value.as_c_str(), value);
        assert_eq!(event.option_name.as_c_str(), c"ascii_mode");
        assert_eq!(event.label.as_c_str(), label);
        assert!(engine.take_notification().is_none());
    }
    state
        .policy
        .configure_client(engine, a, c"example.exe", true);
    let mut property = [0u8; 64];
    assert!(
        engine
            .runtime()
            .unwrap()
            .property_into(a, c"client_app", &mut property)
            .unwrap()
    );
    assert_eq!(
        std::ffi::CStr::from_bytes_until_nul(&property).unwrap(),
        c"example.exe"
    );
    assert_eq!(state.policy.inline(engine, a, true, true), Some(false));
    assert!(!engine.option(a, c"inline_preedit"));
    crate::EnginePolicy::set_inline(engine, a, true);
    assert!(engine.option(a, c"inline_preedit"));
    assert!(!engine.option(a, c"soft_cursor"));
    engine.set_option(a, c"ascii_mode", false);
    engine.set_option(b, c"ascii_mode", false);
    state.registry.set_active(first);
    state.registry.set_global_ascii(true);
    let plan = dispatch_session(
        engine,
        &mut state.registry,
        0,
        Command::SetOption(c"ascii_mode", true),
    );
    assert_eq!(plan.target(), first);
    assert_eq!(plan.native_effects().bits(), 2);
    assert!(engine.option(a, c"ascii_mode"));
    assert!(engine.option(b, c"ascii_mode"));
    dispatch_session(
        engine,
        &mut state.registry,
        0,
        Command::SetOption(c"ascii_mode", false),
    );
    engine.set_option(a, c"vim_mode", true);
    assert!(!engine.process_key(
        a,
        KeyEvent {
            code: 0xff1b,
            modifiers: 0
        }
    ));
    assert!(engine.option(a, c"ascii_mode"));
    engine.set_option(a, c"ascii_mode", false);
    let mut schema_layers = Vec::new();
    let mut icons = Vec::new();
    theme::schema(
        engine,
        c"fixture",
        false,
        |_, layer, name| {
            schema_layers.push((layer, name.to_string_lossy().into_owned()));
            true
        },
        |kind, name| {
            icons.push((kind, name.map(|name| name.to_string_lossy().into_owned())));
            true
        },
    );
    assert_eq!(
        schema_layers,
        vec![
            (Layer::Schema, String::new()),
            (Layer::Colors, "schema_light".into())
        ]
    );
    assert_eq!(icons[0], (Icon::Native, Some("native.ico".into())));
    let mut dark_layers = Vec::new();
    theme::schema(
        engine,
        c"fixture",
        true,
        |_, layer, name| {
            dark_layers.push((layer, name.to_string_lossy().into_owned()));
            true
        },
        |_, _| true,
    );
    assert_eq!(
        dark_layers.last(),
        Some(&(Layer::Colors, "global_dark".into()))
    );
    assert_eq!(state.presentation.schema_timeout(&state.policy), 731);
    state.registry.set_synced(first, true);
    assert_eq!(
        state
            .presentation
            .observe_schema(&mut state.registry, first, c"fixture"),
        SchemaChange::Reload
    );
    assert!(!state.registry.synced(first));
    assert_eq!(
        state
            .presentation
            .observe_schema(&mut state.registry, first, c".default"),
        SchemaChange::Selector
    );
    assert_eq!(
        state
            .presentation
            .observe_schema(&mut state.registry, first, c".default"),
        SchemaChange::Unchanged
    );

    press(&mut state, first, b'y'.into());
    press(&mut state, first, b'i'.into());
    let engine = &state.engine;
    {
        let context = engine.context(a).unwrap();
        assert_eq!(
            context.composition_view().preedit.unwrap().as_c_str(),
            c"yi"
        );
        assert!(context.menu_info().num_candidates >= 2);
        assert_eq!(
            context
                .candidate_at(0)
                .unwrap()
                .text
                .unwrap()
                .as_c_str()
                .to_str()
                .unwrap(),
            "一"
        );
    }
    let mark: Vec<_> = "*".encode_utf16().collect();
    for mode in [
        PreeditMode::Composition,
        PreeditMode::Preview,
        PreeditMode::PreviewAll,
    ] {
        state.registry.set_synced(first, false);
        let options = Options {
            mark: &mark,
            preedit_mode: Some(mode),
            label_enabled: true,
            comment_enabled: true,
            inline_preedit: true,
            reserve_mark_space: true,
        };
        let response = assembly::assemble(
            engine,
            &mut state.registry,
            first,
            &options,
            |label, out| {
                out[..label.len()].copy_from_slice(label);
                Some(label.len())
            },
            || Some("style fixture".encode_utf16().collect()),
        )
        .unwrap();
        let header = String::from_utf16(&response.header[..response.header_len]).unwrap();
        let body = String::from_utf16(&response.body).unwrap();
        assert!(header.contains("status,ctx,config,style"), "{header}");
        assert!(
            body.contains("ctx.cand=22 serialization::archive"),
            "{body}"
        );
        assert!(body.contains("ctx.preedit="));
        assert!(body.contains("config.inline_preedit=1"));
        assert!(state.registry.synced(first));
        let next = assembly::assemble(
            engine,
            &mut state.registry,
            first,
            &options,
            |label, out| {
                out[..label.len()].copy_from_slice(label);
                Some(label.len())
            },
            || panic!("style already synchronized"),
        )
        .unwrap();
        assert!(!String::from_utf16_lossy(&next.header[..next.header_len]).contains("style"));
    }
    assert!(engine.highlight(a, 1));
    assert!(engine.change_page(a, crate::PageDirection::Next));
    assert!(engine.change_page(a, crate::PageDirection::Previous));
    assert!(engine.select(a, 0));
    assert!(
        !engine
            .take_commit(a)
            .unwrap()
            .text_view()
            .unwrap()
            .as_c_str()
            .to_bytes()
            .is_empty()
    );
    engine.clear(a);
    assert!(!engine.status(a).unwrap().is_composing);
    assert!(engine.find(a));
    let plan = dispatch_session(engine, &mut state.registry, first, Command::Remove);
    assert_eq!(plan.native_effects().bits(), 8);
    assert!(!engine.find(a));
    assert_eq!(state.registry.lookup(first), 0);
    assert_eq!(
        stop_service(&mut state.engine, &mut state.registry),
        ServiceState::Stopped
    );
    assert_eq!(state.registry.lookup(second), 0);
    assert_eq!(state.registry.active(), 0);
    assert_eq!(
        initialize(&mut state, false, false, false, &mut layers),
        ServiceState::Ready
    );
    let fresh = state.registry.create(&state.engine).unwrap().get();
    assert!(fresh > second);
    assert!(dispatch_session(&state.engine, &mut state.registry, fresh, Command::Find).handled());
    assert_eq!(
        stop_service(&mut state.engine, &mut state.registry),
        ServiceState::Stopped
    );
}
