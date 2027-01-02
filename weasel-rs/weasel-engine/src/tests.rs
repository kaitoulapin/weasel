use std::{fs, sync::Mutex};

static REAL_RUNTIME: Mutex<()> = Mutex::new(());

use crate::{
    ConfigRead, EngineState, KeyEvent, ServiceState, SessionCommand as Command, StartupOptions,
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
    let _exclusive = REAL_RUNTIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (root, traits) = fixture();
    let mut state = EngineState::prepare(traits, 42).unwrap();
    let mut layers = Vec::new();
    assert_eq!(
        initialize(&mut state, true, false, true, &mut layers),
        ServiceState::DeployerRunning
    );
    let first_resume = initialize_service(
        &mut state.engine,
        &mut state.registry,
        &mut state.policy,
        &mut state.presentation,
        StartupOptions {
            deployer_running: false,
            resume_only: true,
            render: true,
            dark: true,
        },
        |_, layer, name| {
            layers.push((layer, name.to_string_lossy().into_owned()));
            true
        },
    );
    assert!(first_resume.maintenance_completed);
    assert_eq!(first_resume.state, ServiceState::Ready);
    let immediate = state.registry.create(&state.engine).unwrap().get();
    let native = state.registry.lookup(immediate);
    assert!(state.engine.select_schema(native, c"fixture"));
    press(&mut state, immediate, u16::from(b'a'));
    state.registry.remove(&state.engine, immediate);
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
        let frontend = engine.frontend_config().unwrap();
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
        let fallback = weasel_config::frontend_snapshot::FrontendSnapshot::load_legacy(
            &root.path().join("shared"),
            &root.path().join("user"),
        )
        .unwrap();
        assert!(fallback.rabbit().is_none());
        let rabbit = fallback.effective();
        // An orphaned compiled Rabbit file must not override Weasel.
        assert_eq!(rabbit.integer("style/font_point").unwrap(), Some(17));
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
        assert_eq!(
            config.string("fixture/text").unwrap().as_deref(),
            Some("fixture value long enough")
        );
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

#[test]
fn automatic_deployment_restores_rabbit_and_preserves_patch_order() {
    let _exclusive = REAL_RUNTIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (root, traits) = fixture();
    let shared = root.path().join("shared");
    let user = root.path().join("user");
    fs::write(
        shared.join("rabbit.yaml"),
        r#"
__include: build/.rabbit/weasel-base.custom:/
rabbit_config_version: '1'
__patch:
  - weasel.custom:/patch?
  - rabbit.custom:/patch?
style:
  font_point: 13
  label_font_point: 11
"#,
    )
    .unwrap();
    let mut state = EngineState::prepare(traits, 42).unwrap();
    let mut layers = Vec::new();
    initialize(&mut state, false, false, true, &mut layers);
    let yaml = user.join("build/default.yaml");
    let binary = user.join("build/default.config.bin");
    match std::env::var("WEASEL_LIBRIME_DELIVERY").as_deref() {
        Ok("nightly") => assert!(binary.is_file() && !yaml.exists()),
        Ok("stable") => assert!(yaml.is_file() && !binary.exists()),
        Ok(other) => panic!("unexpected delivery: {other}"),
        Err(_) => assert_ne!(yaml.is_file(), binary.is_file()),
    }
    assert!(user.join("build/rabbit.yaml").is_file());
    let read_font = |state: &EngineState| {
        let config = state.engine.frontend_config().unwrap();
        config.integer("style/font_point").unwrap()
    };
    assert_eq!(read_font(&state), Some(13));
    assert!(!state.policy.discard_preedit_on_external_termination);
    stop_service(&mut state.engine, &mut state.registry);
    fs::write(
        user.join("weasel.custom.yaml"),
        "patch:\n  style/font_point: 19\n  style/label_font_point: 12\n",
    )
    .unwrap();
    fs::write(
        user.join("rabbit.custom.yaml"),
        "patch:\n  style/font_point: 23\n  discard_preedit_on_external_termination: true\n  experimental/independent_rendering: true\n  experimental/disable_render_fallback: true\n  experimental/render_backend: vello\n  experimental/vello_gpu_backend: vulkan\n  experimental/renderer_priority: high\n",
    )
    .unwrap();
    fs::remove_file(user.join("build/rabbit.yaml")).unwrap();
    assert!(!user.join("build/.rabbit/weasel-base.custom.yaml").exists());
    initialize(&mut state, false, false, true, &mut layers);
    assert!(user.join("build/rabbit.yaml").is_file());
    assert_eq!(read_font(&state), Some(23));
    assert!(state.policy.discard_preedit_on_external_termination);
    {
        let config = state.engine.frontend_config().unwrap();
        assert_eq!(config.integer("style/label_font_point").unwrap(), Some(12));
        assert_eq!(
            crate::RendererPreferences::from_config(Some(config)).priority,
            weasel_core::render_backend::RendererPriority::High as u8
        );
        assert_eq!(
            crate::RendererPreferences::from_config(Some(config)).mode,
            if cfg!(feature = "independent-rendering") {
                8
            } else {
                0
            }
        );
    }
    // The native workspace is now current. Missing frontend outputs must
    // also recover when the incremental maintenance check has nothing to do.
    assert_eq!(
        initialize(&mut state, false, false, true, &mut layers),
        ServiceState::Ready
    );
    stop_service(&mut state.engine, &mut state.registry);
    fs::remove_file(user.join("build/rabbit.yaml")).unwrap();
    assert_eq!(
        initialize(&mut state, false, false, true, &mut layers),
        ServiceState::Ready
    );
    assert!(user.join("build/rabbit.yaml").is_file());
    assert_eq!(read_font(&state), Some(23));
    stop_service(&mut state.engine, &mut state.registry);
    fs::remove_file(shared.join("rabbit.yaml")).unwrap();
    assert_eq!(
        initialize(&mut state, false, false, true, &mut layers),
        ServiceState::Ready
    );
    assert_eq!(read_font(&state), Some(19));
    assert!(user.join("rabbit.custom.yaml").is_file());
}

#[test]
fn frontend_compile_failure_does_not_disable_input() {
    let _exclusive = REAL_RUNTIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (root, traits) = fixture();
    fs::write(
        root.path().join("shared/rabbit.yaml"),
        "rabbit_config_version: '1'\n",
    )
    .unwrap();
    let build = root.path().join("user/build");
    fs::create_dir(&build).unwrap();
    // Force a filesystem error when creating the private baseline directory.
    fs::write(build.join(".rabbit"), "not a directory").unwrap();
    let mut state = EngineState::prepare(traits, 42).unwrap();
    let result = initialize_service(
        &mut state.engine,
        &mut state.registry,
        &mut state.policy,
        &mut state.presentation,
        StartupOptions {
            deployer_running: false,
            resume_only: false,
            render: true,
            dark: false,
        },
        |_, _, _| true,
    );
    assert!(matches!(result.state, ServiceState::Ready));
    assert!(result.frontend_error.is_some());
    assert!(result.style_loaded);
    let session = state.engine.create();
    assert_ne!(session, 0);
    assert!(state.engine.select_schema(session, c"fixture"));
    assert!(state.engine.process_key(
        session,
        KeyEvent {
            code: u16::from(b'a'),
            modifiers: 0
        }
    ));
}

#[test]
#[ignore = "requires the staged distribution in WEASEL_BUNDLED_DATA_DIR"]
fn staged_bundle_cold_start_automatically_compiles_rabbit() {
    let _exclusive = REAL_RUNTIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (_root, mut traits) = fixture();
    let shared = std::path::PathBuf::from(std::env::var_os("WEASEL_BUNDLED_DATA_DIR").unwrap());
    traits
        .set_shared_data_dir(shared.to_str().unwrap())
        .unwrap();
    traits
        .set_prebuilt_data_dir(shared.to_str().unwrap())
        .unwrap();
    let start = std::time::Instant::now();
    let mut state = EngineState::prepare(traits, 42).unwrap();
    let result = initialize_service(
        &mut state.engine,
        &mut state.registry,
        &mut state.policy,
        &mut state.presentation,
        StartupOptions {
            deployer_running: false,
            resume_only: false,
            render: true,
            dark: false,
        },
        |_, _, _| true,
    );
    assert!(
        result.frontend_error.is_none(),
        "{:?}",
        result.frontend_error
    );
    assert!(result.style_loaded);
    eprintln!("Automatic cold bundle deployment: {:?}", start.elapsed());
    let runtime = state.engine.runtime().unwrap();
    let rabbit = runtime.open_config("rabbit").unwrap().unwrap();
    assert_eq!(
        rabbit.string("style/color_scheme").unwrap().as_deref(),
        Some("win11_light")
    );
    assert_eq!(
        rabbit.boolean("style/layout/reserve_mark_space").unwrap(),
        Some(true)
    );
    let session = runtime.create_session_id().unwrap();
    runtime.select_schema_cstr(session, c"rime_ice").unwrap();
    for code in b"nihao" {
        assert!(state.engine.process_key(
            session,
            KeyEvent {
                code: u16::from(*code),
                modifiers: 0
            }
        ));
    }
    assert_eq!(
        state
            .engine
            .context(session)
            .unwrap()
            .menu_info()
            .num_candidates,
        6
    );
}

#[test]
fn global_schema_sync_is_opt_in_and_preserves_composition() {
    let _exclusive = REAL_RUNTIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for enabled in [false, true] {
        let (root, traits) = fixture();
        let shared = root.path().join("shared");
        let base = fs::read_to_string(shared.join("default.yaml")).unwrap();
        let base = base.replace(
            "  - schema: fixture",
            "  - schema: fixture\n  - schema: alternate",
        );
        fs::write(
            shared.join("default.yaml"),
            format!("{base}\nswitcher:\n  hotkeys: [Control+grave]\n  fold_options: true\n"),
        )
        .unwrap();
        let alternate = fs::read_to_string(shared.join("fixture.schema.yaml"))
            .unwrap()
            .replace("schema_id: fixture", "schema_id: alternate")
            .replace("name: Fixture", "name: Alternate");
        fs::write(shared.join("alternate.schema.yaml"), alternate).unwrap();
        if enabled {
            fs::write(shared.join("rabbit.yaml"), "__include: build/.rabbit/weasel-base.custom:/\nrabbit_config_version: '1'\nglobal_schema: true\n").unwrap();
        }
        let mut state = EngineState::prepare(traits, 42).unwrap();
        assert_eq!(
            initialize(&mut state, false, false, false, &mut Vec::new()),
            ServiceState::Ready
        );
        let a = state.registry.create(&state.engine).unwrap().get();
        let b = state.registry.create(&state.engine).unwrap().get();
        let idle = state.registry.create(&state.engine).unwrap().get();
        let na = state.registry.lookup(a);
        let nb = state.registry.lookup(b);
        let schema =
            |engine: &crate::SessionEngine, id| engine.status(id).unwrap().schema_id().into_owned();
        assert_eq!(schema(&state.engine, na), "fixture");
        assert_eq!(schema(&state.engine, nb), "fixture");
        let _ = dispatch_session(
            &state.engine,
            &mut state.registry,
            b,
            Command::Key(KeyEvent {
                code: u16::from(b'a'),
                modifiers: 0,
            }),
        );
        assert!(state.engine.status(nb).unwrap().is_composing);
        for key in [
            KeyEvent {
                code: 0x60,
                modifiers: 4,
            },
            KeyEvent {
                code: 0x60,
                modifiers: 4,
            },
            KeyEvent {
                code: 0xff0d,
                modifiers: 0,
            },
        ] {
            let _ = dispatch_session(&state.engine, &mut state.registry, a, Command::Key(key));
        }
        assert_eq!(schema(&state.engine, na), "alternate");
        // No focus event from the client: the very first key must still use
        // the selected scheme and request a fresh native style if needed.
        let first_key = dispatch_session(
            &state.engine,
            &mut state.registry,
            idle,
            Command::Key(KeyEvent {
                code: u16::from(b'a'),
                modifiers: 0,
            }),
        );
        assert_eq!(
            first_key
                .native_effects()
                .contains(crate::NativeEffects::RELOAD_STYLE),
            enabled
        );
        assert_eq!(
            schema(&state.engine, state.registry.lookup(idle)),
            if enabled { "alternate" } else { "fixture" }
        );
        let c = state.registry.create(&state.engine).unwrap().get();
        assert_eq!(schema(&state.engine, state.registry.lookup(c)), "alternate");
        let focus = dispatch_session(&state.engine, &mut state.registry, b, Command::FocusIn);
        assert!(
            !focus
                .native_effects()
                .contains(crate::NativeEffects::RELOAD_STYLE)
        );
        assert_eq!(schema(&state.engine, nb), "fixture");
        assert!(state.engine.status(nb).unwrap().is_composing);
        let _ = dispatch_session(&state.engine, &mut state.registry, b, Command::Commit);
        assert!(!state.engine.status(nb).unwrap().is_composing);
        state.engine.set_option(nb, c"ascii_mode", true);
        let focus = dispatch_session(&state.engine, &mut state.registry, b, Command::FocusIn);
        assert_eq!(
            focus
                .native_effects()
                .contains(crate::NativeEffects::RELOAD_STYLE),
            enabled
        );
        assert_eq!(
            schema(&state.engine, nb),
            if enabled { "alternate" } else { "fixture" }
        );
        assert!(state.engine.option(nb, c"ascii_mode"));
        assert_eq!(schema(&state.engine, na), "alternate");
        // Repeated focus does not reapply the same scheme.
        let focus = dispatch_session(&state.engine, &mut state.registry, b, Command::FocusIn);
        assert!(
            !focus
                .native_effects()
                .contains(crate::NativeEffects::RELOAD_STYLE)
        );
        stop_service(&mut state.engine, &mut state.registry);
    }
}

#[test]
fn owned_styles_resolve_real_schema_and_application_overrides() {
    let _exclusive = REAL_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    let (_root, traits) = fixture();
    let mut state = EngineState::prepare(traits, 99).unwrap();
    let mut styles = crate::SessionStyles::default();
    let palette = [0xff112233; 9];
    let started = initialize_service(
        &mut state.engine,
        &mut state.registry,
        &mut state.policy,
        &mut state.presentation,
        StartupOptions {
            deployer_running: false,
            resume_only: false,
            render: true,
            dark: false,
        },
        |config, layer, name| styles.base_layer(config, layer, name, palette),
    );
    assert_eq!(started.state, ServiceState::Ready);
    assert_eq!(styles.base().values.font_point, 17);
    for (app, inline) in [(c"example.exe", false), (c"other.exe", true)] {
        let id = state.registry.create(&state.engine).unwrap().get();
        assert!(styles.prepare(&state.registry, id));
        let session = state.registry.lookup(id);
        state
            .policy
            .configure_client(&state.engine, session, app, true);
        assert!(styles.refresh(&mut state, id, true, palette).is_some());
        assert_eq!(styles.get(id).values.inline_preedit, inline);
        assert_eq!(styles.get(id).values.back_color & 0xffffff, 0x987654);
        assert_eq!(state.engine.option(session, c"inline_preedit"), inline);
        styles.erase(id);
    }
    assert!(styles.ids().is_empty());
}

#[test]
fn real_runtime_preserves_long_configuration_scalars() {
    let _exclusive = REAL_RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    let (root, traits) = fixture();
    let font = format!(
        "{}{}",
        "Segoe UI Emoji:2600:2600,".repeat(180),
        "Microsoft YaHei,\u{5b57}\u{4f53}"
    );
    assert!(font.len() > 4096);
    let theme_name = "dark".repeat(80);
    let notification = "long_option".repeat(30);
    let icon_name = format!("{}.ico", "long_icon".repeat(32));
    let frontend = include_str!("../testdata/weasel.yaml")
        .replace(
            "font_face: 'Segoe UI'",
            &format!("font_face: '{font}'\n  comment_font_face: '{font}'"),
        )
        .replace("global_dark", &theme_name)
        .replace(
            "[ascii_mode, schema]",
            &format!("[ascii_mode, {notification}]"),
        );
    fs::write(root.path().join("shared/weasel.yaml"), frontend).unwrap();
    let schema = include_str!("../testdata/fixture.schema.yaml").replace("native.ico", &icon_name);
    fs::write(root.path().join("shared/fixture.schema.yaml"), schema).unwrap();
    let mut state = EngineState::prepare(traits, 42).unwrap();
    let mut styles = crate::SessionStyles::default();
    let palette = [0xff112233; 9];
    let started = initialize_service(
        &mut state.engine,
        &mut state.registry,
        &mut state.policy,
        &mut state.presentation,
        StartupOptions {
            deployer_running: false,
            resume_only: false,
            render: true,
            dark: true,
        },
        |config, layer, name| styles.base_layer(config, layer, name, palette),
    );
    assert_eq!(started.state, ServiceState::Ready);
    let expected: Vec<_> = font.encode_utf16().collect();
    assert_eq!(styles.base().font_face, expected);
    assert_eq!(styles.base().comment_font_face, expected);
    assert_eq!(styles.base().label_font_face, expected);
    assert_eq!(styles.base().values.back_color, 0xff123456);
    assert!(
        state
            .policy
            .notice(
                b"option",
                notification.as_bytes(),
                notification.as_bytes(),
                false,
                false
            )
            .1
    );
    assert!(
        !state
            .policy
            .notice(
                b"option",
                notification.as_bytes(),
                &notification.as_bytes()[..256],
                false,
                false
            )
            .1
    );
    let mut native_icon = None;
    theme::schema(
        &state.engine,
        c"fixture",
        false,
        |_, _, _| true,
        |kind, value| {
            if kind == Icon::Native {
                native_icon = value.map(|name| name.to_string_lossy().into_owned());
            }
            true
        },
    );
    assert_eq!(native_icon.as_deref(), Some(icon_name.as_str()));
    stop_service(&mut state.engine, &mut state.registry);
}

#[test]
fn standalone_frontend_reload_defers_policy_and_preserves_composition() {
    let _exclusive = REAL_RUNTIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (root, traits) = fixture();
    let user = root.path().join("user");
    let mut frontend = crate::Frontend::new(
        EngineState::prepare(traits, 42).unwrap(),
        [0; 9],
        Default::default(),
    );
    assert_eq!(
        frontend.initialize(false, false, false).state,
        ServiceState::Ready
    );
    let (id, _, _) = frontend.create_session(c"test.exe").unwrap();
    let session = frontend.state.registry.lookup(id.get());
    assert!(frontend.state.engine.select_schema(session, c"fixture"));
    assert!(
        frontend
            .command(
                id.get(),
                Command::Key(KeyEvent {
                    code: u16::from(b'a'),
                    modifiers: 0
                })
            )
            .0
    );
    assert!(frontend.state.engine.status(session).unwrap().is_composing);
    let old = frontend.state.engine.frontend_config().unwrap().clone();
    fs::write(
        user.join("weasel.custom.yaml"),
        "patch:\n  style/font_point: 27\n  global_ascii: true\n",
    )
    .unwrap();
    assert!(frontend.reload_frontend_config());
    assert_eq!(frontend.state.engine.frontend_config().unwrap(), &old);
    assert!(frontend.state.engine.status(session).unwrap().is_composing);
    assert_eq!(frontend.state.registry.lookup(id.get()), session);
    frontend.command(id.get(), Command::Clear);
    use crate::ConfigRead;
    assert_eq!(
        frontend
            .state
            .engine
            .frontend_config()
            .unwrap()
            .integer("style/font_point")
            .unwrap(),
        Some(27)
    );
    assert_eq!(frontend.state.registry.lookup(id.get()), session);
    let applied = frontend.state.engine.frontend_config().unwrap().clone();
    fs::write(user.join("weasel.custom.yaml"), "patch: [invalid\n").unwrap();
    assert!(!frontend.reload_frontend_config());
    assert_eq!(frontend.state.engine.frontend_config().unwrap(), &applied);
    assert_eq!(frontend.state(), ServiceState::Ready);
    frontend.stop();
}
