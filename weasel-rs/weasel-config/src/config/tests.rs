use super::*;

// A minimal frontend fixture for tests that supply their own theme defaults.
const RABBIT_FRONTEND_FIXTURE: &str = r#"__include: build/.rabbit/weasel-base.custom:/
rabbit_config_version: "1"
__patch:
  - weasel.custom:/patch?
  - rabbit.custom:/patch?
"#;

// librime deliberately permits only one headless runtime per process.
static RUNTIME_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn published_frontend(user: &Path) -> rime_config::Node {
    rime_config::parse_yaml(&fs::read_to_string(user.join("build/rabbit.yaml")).unwrap()).unwrap()
}

fn frontend_text<'a>(root: &'a rime_config::Node, key: &str) -> Option<&'a str> {
    root.get(key).and_then(rime_config::Node::as_str)
}

fn native_cache(user: &Path, id: &str, schema: bool) -> PathBuf {
    let path = crate::frontend_deploy::native_cache_path(user, id, schema);
    assert!(path.is_file(), "missing native output: {path:?}");
    path
}

/// Read the native compiled tree through its public Config API, independently
/// of its cache representation and without duplicating the binary codec.
fn native_tree(config: &rime_api::Config<'_>, path: &str) -> rime_config::Node {
    use rime_config::Node;
    if let Some(entries) = config.map_entries(path).unwrap() {
        return Node::map(
            entries
                .into_iter()
                .filter_map(|entry| {
                    let key = entry.key.unwrap();
                    if path.is_empty() && key == "__build_info" {
                        return None;
                    }
                    Some((key, native_tree(config, &entry.path)))
                })
                .collect(),
        );
    }
    if let Some(entries) = config.list_entries(path).unwrap() {
        return Node::list(
            entries
                .into_iter()
                .map(|entry| native_tree(config, &entry.path))
                .collect(),
        );
    }
    config
        .string(path)
        .unwrap()
        .map(Node::scalar)
        .unwrap_or_default()
}

fn open_native_oracle(profile: &Profile) -> rime_api::Engine {
    let settings = profile.settings().unwrap();
    let mut traits = rime_api::Traits::new();
    traits
        .set_shared_data_dir(settings.shared_data_dir)
        .unwrap();
    traits
        .set_prebuilt_data_dir(settings.shared_data_dir)
        .unwrap();
    traits.set_user_data_dir(settings.user_data_dir).unwrap();
    traits.set_log_dir(settings.log_dir).unwrap();
    traits.set_app_name(settings.app_name).unwrap();
    rime_api::Engine::new(traits).unwrap()
}

#[test]
fn dictionary_roundtrip_and_sync_use_real_isolated_databases() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    fs::create_dir(&shared).unwrap();
    let sync = root.path().join("sync");
    let make_profile = |id: &str| {
        let user = root.path().join(id);
        fs::create_dir(&user).unwrap();
        let profile =
            Profile::new(&shared, &user, &root.path().join("log"), "Weasel test").unwrap();
        // Each installation has an independent user database, sharing only
        // this disposable sync directory.
        fs::write(
            user.join("installation.yaml"),
            format!(
                "installation_id: {id}\nsync_dir: '{}'\nbackup_config_files: true\n",
                sync.to_str().unwrap().replace('\\', "/")
            ),
        )
        .unwrap();
        (profile, user)
    };
    let (local, local_dir) = make_profile("local");
    let (peer, _) = make_profile("peer");
    let (restored, restored_dir) = make_profile("restored");
    let name = "fixture";
    let source = root.path().join("local.tsv");
    let exported = root.path().join("exported.tsv");
    let peer_file = root.path().join("peer.tsv");
    let mut text = String::new();
    for i in 0..20_000 {
        use std::fmt::Write;
        writeln!(text, "詞{i}\tcode{i}\t{}", i % 100 + 1).unwrap();
    }
    fs::write(&source, text).unwrap();
    fs::write(&peer_file, "peer\tpeer\t1\n").unwrap();
    assert_eq!(
        import_dictionary(&local, name, source.to_str().unwrap()).unwrap(),
        20_000
    );
    assert_eq!(read_dictionary_names(&local_dir).unwrap(), [name]);
    assert_eq!(
        export_dictionary(&local, name, exported.to_str().unwrap()).unwrap(),
        20_000
    );
    let rows = |path: &Path| {
        let value = fs::read_to_string(path).unwrap();
        let mut rows = value
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        rows.sort_unstable();
        rows
    };
    assert_eq!(rows(&source), rows(&exported));
    let snapshot = backup_dictionary(&local, name).unwrap();
    assert!(snapshot.is_file());
    assert_eq!(snapshot, sync.join("local").join("fixture.userdb.txt"));
    restore_dictionary(&restored, snapshot.to_str().unwrap()).unwrap();
    assert_eq!(read_dictionary_names(&restored_dir).unwrap(), [name]);
    assert_eq!(
        export_dictionary(&restored, name, exported.to_str().unwrap()).unwrap(),
        20_000
    );
    assert_eq!(rows(&source), rows(&exported));

    assert_eq!(
        import_dictionary(&peer, name, peer_file.to_str().unwrap()).unwrap(),
        1
    );
    assert!(backup_dictionary(&peer, name).unwrap().is_file());
    fs::write(local_dir.join("weasel.custom.yaml"), "patch: {}\n").unwrap();
    sync_profile(&local).unwrap();
    assert_eq!(
        export_dictionary(&local, name, exported.to_str().unwrap()).unwrap(),
        20_001
    );
    let mut expected = rows(&source);
    expected.extend(rows(&peer_file));
    expected.sort_unstable();
    assert_eq!(rows(&exported), expected);
    assert_eq!(
        fs::read_to_string(sync.join("local/weasel.custom.yaml")).unwrap(),
        "patch: {}\n"
    );
}

#[test]
fn operates_on_typed_configuration_in_an_isolated_profile() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    // Use unique local IPC names. The test never contacts the running Weasel.
    let suffix = format!("{}-{:?}", std::process::id(), std::thread::current().id());
    let mutex: Vec<u16> = format!("WeaselConfigTest-{suffix}")
        .encode_utf16()
        .collect();
    let pipe: Vec<u16> = format!(r"\\.\pipe\WeaselConfigTest-{suffix}")
        .encode_utf16()
        .collect();
    let run = |operation: &mut dyn FnMut() -> Result<()>| {
        let guard = Maintenance::acquire_with_mutex(pipe.clone(), &mutex)
            .unwrap()
            .expect("fixture lock was not released");
        with_maintenance(guard, operation)
    };
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("data");
    let user = root.path().join("user");
    let log = root.path().join("log");
    std::fs::create_dir(&shared).unwrap();
    std::fs::create_dir(&user).unwrap();
    std::fs::write(
        shared.join("default.yaml"),
        "config_version: '1.0'\nschema_list:\n  - schema: alpha\n",
    )
    .unwrap();
    for id in ["alpha", "beta"] {
        std::fs::write(shared.join(format!("{id}.schema.yaml")), format!(
                "schema:\n  schema_id: {id}\n  name: {id}\n  version: '1.0'\nengine:\n  processors: [speller, selector, express_editor]\n  segmentors: [abc_segmentor, fallback_segmentor]\n  translators: [table_translator]\nspeller:\n  alphabet: abcdefghijklmnopqrstuvwxyz\ntranslator:\n  dictionary: {id}\n")).unwrap();
        std::fs::write(
            shared.join(format!("{id}.dict.yaml")),
            format!("---\nname: {id}\nversion: '1.0'\nsort: by_weight\n...\n一\tyi\t1\n"),
        )
        .unwrap();
    }
    std::fs::write(shared.join("weasel.yaml"),
            "config_version: '1.0'\nstyle:\n  color_scheme: paper\npreset_color_schemes:\n  paper:\n    name: Paper\n  dusk:\n    name: Dusk\n  snow:\n    name: Snow\n").unwrap();
    fs::write(shared.join("rabbit.yaml"), RABBIT_FRONTEND_FIXTURE).unwrap();
    let scheme_file = user.join("default.custom.yaml");
    let theme_file = user.join("weasel.custom.yaml");
    let profile = Profile::new(&shared, &user, &log, "Weasel test").unwrap();

    // First installation requires neither a settings dialog nor customization
    // metadata. Deploy the bundled defaults into a brand-new user profile.
    run(&mut || deploy(&profile)).unwrap();
    native_cache(&user, "default", false);
    assert!(user.join("build/rabbit.yaml").is_file());
    assert!(!user.join("build/weasel.yaml").exists());
    assert_eq!(read_schemes(&profile).unwrap().enabled, ["alpha"]);
    assert_eq!(
        read_themes(&profile).unwrap().light.as_deref(),
        Some("paper")
    );
    assert!(!scheme_file.exists());
    assert!(!theme_file.exists());

    // Upgrades must also work with manually edited, unsigned patches and
    // preserve their bytes. There is no "first run" customization marker.
    let custom_scheme = "patch:\n  'menu/page_size': 7\n";
    let custom_theme = "patch:\n  'style/font_point': 23\n";
    std::fs::write(&scheme_file, custom_scheme).unwrap();
    std::fs::write(&theme_file, custom_theme).unwrap();

    run(&mut || deploy(&profile)).unwrap();
    assert_eq!(fs::read_to_string(&scheme_file).unwrap(), custom_scheme);
    assert_eq!(fs::read_to_string(&theme_file).unwrap(), custom_theme);
    run(&mut || {
        let schemes = read_schemes(&profile)?;
        assert_eq!(schemes.enabled, ["alpha"]);
        assert_eq!(
            schemes
                .available
                .iter()
                .map(|schema| schema.id.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "beta"]
        );
        Ok(())
    })
    .unwrap();
    let built =
        rime_config::parse_yaml(&fs::read_to_string(user.join("build/rabbit.yaml")).unwrap())
            .unwrap();
    assert_eq!(
        built
            .get("style/font_point")
            .and_then(rime_config::Node::as_i32),
        Some(23)
    );
    let before = std::fs::read(&scheme_file).unwrap();
    for ids in [vec!["unknown".into()], vec!["alpha".into(), "alpha".into()]] {
        assert!(run(&mut || write_schemes(&profile, &ids)).is_err());
        assert_eq!(std::fs::read(&scheme_file).unwrap(), before);
    }
    run(&mut || write_schemes(&profile, &["beta".into(), "alpha".into()])).unwrap();
    run(&mut || {
        assert_eq!(read_schemes(&profile)?.enabled, ["beta", "alpha"]);
        let themes = read_themes(&profile)?;
        assert_eq!(themes.light.as_deref(), Some("paper"));
        assert!(themes.dark.is_none());
        assert_eq!(
            themes
                .available
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            ["dusk", "paper", "snow"]
        );
        Ok(())
    })
    .unwrap();
    assert!(
        std::fs::read_to_string(&scheme_file)
            .unwrap()
            .contains("menu/page_size")
    );

    // Force the same dependency timestamp on two different patches. This
    // reproduces Rime's one-second cache collision without timing the test.
    run(&mut || {
        use std::time::{Duration, UNIX_EPOCH};
        let timestamp = UNIX_EPOCH + Duration::from_millis(1_700_000_000_500);
        let set_timestamp = || {
            fs::OpenOptions::new().write(true).open(&scheme_file)?.set_modified(timestamp)
        };
        set_timestamp()?;
        let mut runtime = deployer::open(profile.settings()?)?;
        assert!(runtime.deploy_workspace()?);
        assert_eq!(runtime.switcher_schemas()?.enabled, ["beta", "alpha"]);
        let saved = "patch:\n  'menu/page_size': 7\n  schema_list:\n    - schema: alpha\n    - schema: beta\n";
        fs::write(&scheme_file, saved)?;
        set_timestamp()?;
        assert!(runtime.deploy_workspace()?);
        // The native task reported success, yet the generated selection is stale.
        assert_eq!(runtime.switcher_schemas()?.enabled, ["beta", "alpha"]);
        let mut checks = 0;
        configuration::deploy_saved_patch(
            &mut runtime,
            &profile,
            configuration::SavedPatch::Schemes,
            |runtime| {
                checks += 1;
                Ok(runtime.switcher_schemas()?.enabled == ["alpha", "beta"])
            },
        )?;
        assert_eq!(checks, 2);
        assert_eq!(runtime.switcher_schemas()?.enabled, ["alpha", "beta"]);
        assert_eq!(fs::read_to_string(&scheme_file)?, saved);
        Ok(())
    }).unwrap();
    run(&mut || write_schemes(&profile, &["beta".into(), "alpha".into()])).unwrap();

    let before = std::fs::read(&theme_file).unwrap();
    assert!(
        matches!(run(&mut || write_themes(&profile, Some("snow"), Some("unknown"))), Err(Error::UnknownTheme(id)) if id == "unknown")
    );
    assert_eq!(std::fs::read(&theme_file).unwrap(), before);
    run(&mut || write_themes(&profile, Some("snow"), Some("dusk"))).unwrap();
    run(&mut || write_themes(&profile, Some("paper"), None)).unwrap();
    run(&mut || {
        let themes = read_themes(&profile)?;
        assert_eq!(themes.light.as_deref(), Some("paper"));
        assert_eq!(themes.dark.as_deref(), Some("dusk"));
        Ok(())
    })
    .unwrap();
    run(&mut || write_themes(&profile, Some("snow"), None)).unwrap();
    run(&mut || {
        let themes = read_themes(&profile)?;
        assert_eq!(themes.light.as_deref(), Some("snow"));
        assert_eq!(themes.dark.as_deref(), Some("dusk"));
        Ok(())
    })
    .unwrap();
    let after = std::fs::read_to_string(&theme_file).unwrap();
    assert!(after.contains("style/font_point"));
    assert!(run(&mut || write_themes(&profile, None, Some("unknown"))).is_err());
    assert_eq!(std::fs::read_to_string(&theme_file).unwrap(), after);
    // A color editor patches its preset only, leaving global style and the
    // selected light/dark slots unchanged. An absent color can be overridden.
    let original_yaml = fs::read(shared.join("weasel.yaml")).unwrap();
    let edit = crate::theme::read(&profile, "paper").unwrap();
    assert_eq!(edit.colors.len(), 22);
    assert!(edit.colors.iter().all(|color| color.value.is_none()));
    let draft = std::collections::BTreeMap::from([
        ("back_color".to_owned(), "0xFF345678".to_owned()),
        ("hilited_mark_color".to_owned(), "system.accent".to_owned()),
    ]);
    run(&mut || crate::theme::apply(&profile, &edit, &draft)).unwrap();
    assert_eq!(fs::read(shared.join("weasel.yaml")).unwrap(), original_yaml);
    let patch = fs::read_to_string(&theme_file).unwrap();
    assert!(patch.contains("preset_color_schemes/paper/back_color"));
    assert!(!patch.contains("preset_color_schemes/paper/hilited_mark_color"));
    assert!(!patch.contains("system.accent"));
    let rabbit_file = user.join("rabbit.custom.yaml");
    let rabbit_patch = fs::read_to_string(&rabbit_file).unwrap();
    assert!(rabbit_patch.contains("preset_color_schemes/paper/hilited_mark_color"));
    assert!(rabbit_patch.contains("system.accent"));
    assert!(patch.contains("style/font_point"));
    let snapshot = crate::theme::read(&profile, "paper").unwrap();
    assert_eq!(
        snapshot
            .colors
            .iter()
            .find(|color| color.key == "back_color")
            .unwrap()
            .value
            .as_deref(),
        Some("0xFF345678")
    );
    assert!(
        crate::theme::read(&profile, "snow")
            .unwrap()
            .colors
            .iter()
            .all(|color| color.value.is_none())
    );
    run(&mut || {
        let themes = read_themes(&profile)?;
        assert_eq!(themes.light.as_deref(), Some("snow"));
        assert_eq!(themes.dark.as_deref(), Some("dusk"));
        Ok(())
    })
    .unwrap();
    assert!(run(&mut || crate::theme::apply(&profile, &edit, &draft)).is_err());
    assert_eq!(fs::read_to_string(&theme_file).unwrap(), patch);

    // Global styling must use only top-level style paths and must not touch
    // either selected theme or the existing preset-specific overrides.
    let global = crate::style::read(&profile).unwrap();
    let style_draft = std::collections::BTreeMap::from([
        ("style/layout/type".into(), "horizontal".into()),
        ("style/layout/border".into(), "3".into()),
        ("style/font_face".into(), "Microsoft YaHei".into()),
        ("style/inline_preedit".into(), "true".into()),
        ("style/mark_text".into(), "◇".into()),
    ]);
    run(&mut || crate::style::apply(&profile, &global, &style_draft)).unwrap();
    let new_style = crate::style::read(&profile).unwrap();
    for (key, value) in &style_draft {
        assert_eq!(new_style.values[key].as_ref(), Some(value));
    }
    let updated = fs::read_to_string(&theme_file).unwrap();
    assert!(updated.contains("preset_color_schemes/paper/back_color"));
    assert!(!updated.contains("preset_color_schemes/paper/hilited_mark_color"));
    assert_eq!(fs::read_to_string(&rabbit_file).unwrap(), rabbit_patch);
    assert_eq!(fs::read(shared.join("weasel.yaml")).unwrap(), original_yaml);
    let invalid = std::collections::BTreeMap::from([("style/color_scheme".into(), "dusk".into())]);
    assert!(crate::style::apply(&profile, &new_style, &invalid).is_err());
    assert!(run(&mut || crate::style::apply(&profile, &global, &style_draft)).is_err());
    assert_eq!(fs::read_to_string(&theme_file).unwrap(), updated);
    run(&mut || {
        let themes = read_themes(&profile)?;
        assert_eq!(themes.light.as_deref(), Some("snow"));
        assert_eq!(themes.dark.as_deref(), Some("dusk"));
        Ok(())
    })
    .unwrap();
    // Reverting an extension color to a literal removes the Rabbit override.
    let edit = crate::theme::read(&profile, "paper").unwrap();
    let literal =
        std::collections::BTreeMap::from([("hilited_mark_color".into(), "0xff112233".into())]);
    run(&mut || crate::theme::apply(&profile, &edit, &literal)).unwrap();
    assert!(
        fs::read_to_string(&theme_file)
            .unwrap()
            .contains("preset_color_schemes/paper/hilited_mark_color")
    );
    assert!(
        !fs::read_to_string(&rabbit_file)
            .unwrap()
            .contains("preset_color_schemes/paper/hilited_mark_color")
    );
    let edit = crate::theme::read(&profile, "paper").unwrap();
    assert_eq!(
        edit.colors
            .iter()
            .find(|field| field.key == "hilited_mark_color")
            .unwrap()
            .value
            .as_deref(),
        Some("0xff112233")
    );
    let style = crate::style::read(&profile).unwrap();
    assert_eq!(
        style.values["style/layout/reserve_mark_space"].as_deref(),
        Some("false")
    );
    run(&mut || {
        crate::style::apply(
            &profile,
            &style,
            &std::collections::BTreeMap::from([(
                "style/layout/reserve_mark_space".into(),
                "true".into(),
            )]),
        )
    })
    .unwrap();
    assert!(
        !fs::read_to_string(&theme_file)
            .unwrap()
            .contains("reserve_mark_space")
    );
    assert!(
        fs::read_to_string(&rabbit_file)
            .unwrap()
            .contains("reserve_mark_space")
    );
    assert_eq!(
        crate::style::read(&profile).unwrap().values["style/layout/reserve_mark_space"].as_deref(),
        Some("true")
    );
    std::fs::write(&theme_file, "patch: [malformed\n").unwrap();
    assert!(run(&mut || write_themes(&profile, None, Some("snow"))).is_err());
    assert_eq!(
        std::fs::read_to_string(&theme_file).unwrap(),
        "patch: [malformed\n"
    );
}

#[test]
fn dictionary_listing_only_reads_top_level_names() {
    let root = tempfile::tempdir().unwrap();
    let user = root.path().join("user");
    assert!(read_dictionary_names(&user).unwrap().is_empty());
    assert!(!user.exists());

    fs::create_dir(&user).unwrap();
    fs::create_dir(user.join("词典.userdb")).unwrap();
    fs::write(user.join("alpha.userdb"), b"not an openable database").unwrap();
    fs::write(user.join("backup.userdb.txt"), b"").unwrap();
    fs::write(user.join("UPPER.USERDB"), b"").unwrap();
    fs::create_dir(user.join("sync")).unwrap();
    fs::create_dir(user.join("sync/nested.userdb")).unwrap();
    let installation = user.join("installation.yaml");
    fs::write(&installation, b"distribution_version: 0.18.0.40.old").unwrap();
    let before = fs::metadata(&installation).unwrap().modified().unwrap();

    for _ in 0..3 {
        assert_eq!(read_dictionary_names(&user).unwrap(), ["alpha", "词典"]);
    }

    assert_eq!(
        fs::metadata(&installation).unwrap().modified().unwrap(),
        before
    );
    assert_eq!(
        fs::read(&installation).unwrap(),
        b"distribution_version: 0.18.0.40.old"
    );
    assert_eq!(fs::read_dir(&user).unwrap().count(), 6);
    assert!(read_dictionary_names(&installation).is_err());
}

#[test]
fn installation_metadata_uses_the_release_version_and_is_not_rewritten() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("data");
    let user = root.path().join("user");
    let log = root.path().join("log");
    fs::create_dir(&shared).unwrap();
    let profile = Profile::new(&shared, &user, &log, "Weasel test").unwrap();
    let expected = include_str!("../../../../VERSION").trim();
    assert_eq!(profile.settings().unwrap().distribution_version, expected);
    assert!(
        deployer::open(profile.settings().unwrap())
            .unwrap()
            .update_installation()
    );
    let installation = user.join("installation.yaml");
    let original = fs::read_to_string(&installation).unwrap();
    let line = original
        .lines()
        .find_map(|line| line.strip_prefix("distribution_version: "))
        .unwrap();
    assert_eq!(line.trim_matches(['"', '\'']), expected);

    // A second process in the same release must not touch this file; contents
    // alone are insufficient because the timestamp triggers Rime deployment.
    let past = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    fs::OpenOptions::new()
        .write(true)
        .open(&installation)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(past))
        .unwrap();
    let before = fs::metadata(&installation).unwrap().modified().unwrap();
    assert!(
        deployer::open(profile.settings().unwrap())
            .unwrap()
            .update_installation()
    );
    assert_eq!(
        fs::metadata(&installation).unwrap().modified().unwrap(),
        before
    );
    assert_eq!(fs::read_to_string(installation).unwrap(), original);
}

#[test]
fn plum_selector_uses_the_bundled_executable_and_explicit_profile() {
    let root = tempfile::tempdir().unwrap();
    let user = root.path().join("Rime profile");
    let missing = plum_command(root.path(), &user).unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    let installer = root.path().join("rime-install.exe");
    fs::write(&installer, b"fixture only; never executed").unwrap();
    let command = plum_command(root.path(), &user).unwrap();
    assert_eq!(command.get_program(), installer.as_os_str());
    assert_eq!(command.get_current_dir(), Some(root.path()));
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(
        args,
        [
            std::ffi::OsStr::new("--rime-frontend"),
            std::ffi::OsStr::new("weasel"),
            std::ffi::OsStr::new("--rime-dir"),
            user.as_os_str(),
            std::ffi::OsStr::new("--select"),
            std::ffi::OsStr::new(":all"),
        ]
    );
}

#[test]
fn rabbit_frontend_preserves_four_layer_priority_and_applies_patches_once() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("data");
    let user = root.path().join("user");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(&user).unwrap();
    let source = "config_version: '1.0'\nstyle:\n  font_point: 12\n  margin: 4\n  another: 7\n  list: [base]\n";
    fs::write(shared.join("weasel.yaml"), source).unwrap();
    fs::write(
        shared.join("rabbit.yaml"),
        format!(
            "{}\nstyle:\n  font_point: 18\n  margin: 8\n",
            RABBIT_FRONTEND_FIXTURE
        ),
    )
    .unwrap();
    let standard = "patch:\n  'style/font_point': 12\n  'style/list/@next': user\n";
    let rabbit = "patch:\n  'style/margin': 9\n  'style/list/@next': rabbit\n";
    fs::write(user.join("weasel.custom.yaml"), standard).unwrap();
    fs::write(user.join("rabbit.custom.yaml"), rabbit).unwrap();
    let profile = Profile::new(&shared, &user, &root.path().join("log"), "Weasel test").unwrap();
    assert!(deployer::frontend::deploy(&profile).unwrap());
    {
        let effective = published_frontend(&user);
        assert_eq!(frontend_text(&effective, "style/font_point"), Some("12"));
        assert_eq!(frontend_text(&effective, "style/margin"), Some("9"));
        assert_eq!(frontend_text(&effective, "style/another"), Some("7"));
        for (index, value) in ["base", "user", "rabbit"].into_iter().enumerate() {
            assert_eq!(
                frontend_text(&effective, &format!("style/list/@{index}")),
                Some(value)
            );
        }
        assert!(frontend_text(&effective, "style/list/@3").is_none());
    }
    assert_eq!(
        fs::read_to_string(shared.join("weasel.yaml")).unwrap(),
        source
    );
    assert_eq!(
        fs::read_to_string(user.join("weasel.custom.yaml")).unwrap(),
        standard
    );
    assert_eq!(
        fs::read_to_string(user.join("rabbit.custom.yaml")).unwrap(),
        rabbit
    );
    assert!(!user.join("build/.rabbit/weasel-base.custom.yaml").exists());
    let compiled = user.join("build/rabbit.yaml");
    let modified = fs::metadata(&compiled).unwrap().modified().unwrap();
    assert!(deployer::frontend::deploy(&profile).unwrap());
    assert_eq!(
        fs::metadata(&compiled).unwrap().modified().unwrap(),
        modified
    );
    fs::write(
        shared.join("weasel.yaml"),
        source.replace("another: 7", "another: 21"),
    )
    .unwrap();
    assert!(deployer::frontend::deploy(&profile).unwrap());
    let effective = published_frontend(&user);
    assert_eq!(frontend_text(&effective, "style/another"), Some("21"));
}

#[test]
fn migrates_legacy_flat_extensions_without_overwriting_newer_rabbit_settings() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("data");
    let user = root.path().join("user");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(&user).unwrap();
    fs::write(shared.join("weasel.yaml"), "config_version: '1.0'\nstyle:\n  layout: {}\npreset_color_schemes:\n  paper:\n    back_color: 0xffffff\n").unwrap();
    fs::write(shared.join("rabbit.yaml"), RABBIT_FRONTEND_FIXTURE).unwrap();
    fs::write(user.join("weasel.custom.yaml"), "patch:\n  'style/font_point': 20\n  'style/layout/reserve_mark_space': true\n  'preset_color_schemes/paper/back_color': system.accent\n").unwrap();
    fs::write(
        user.join("rabbit.custom.yaml"),
        "patch:\n  'style/layout/reserve_mark_space': false\n",
    )
    .unwrap();
    let profile = Profile::new(&shared, &user, &root.path().join("log"), "Weasel test").unwrap();
    assert!(deployer::frontend::deploy(&profile).unwrap());
    {
        let stock =
            crate::frontend_snapshot::FrontendSnapshot::compile_stock(&shared, &user).unwrap();
        let patch =
            rime_config::parse_yaml(&fs::read_to_string(user.join("weasel.custom.yaml")).unwrap())
                .unwrap();
        assert_eq!(
            patch
                .get("patch")
                .unwrap()
                .as_map()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["style/font_point"]
        );
        assert_eq!(
            frontend_text(stock.effective(), "preset_color_schemes/paper/back_color"),
            Some("0xffffff")
        );
        assert!(frontend_text(stock.effective(), "style/layout/reserve_mark_space").is_none());
    }
    {
        let effective = published_frontend(&user);
        assert_eq!(
            frontend_text(&effective, "style/layout/reserve_mark_space"),
            Some("false")
        );
        assert_eq!(
            frontend_text(&effective, "preset_color_schemes/paper/back_color"),
            Some("system.accent")
        );
        assert_eq!(frontend_text(&effective, "style/font_point"), Some("20"));
    }
    let standard = fs::read(user.join("weasel.custom.yaml")).unwrap();
    let rabbit = fs::read(user.join("rabbit.custom.yaml")).unwrap();
    assert!(deployer::frontend::deploy(&profile).unwrap());
    assert_eq!(fs::read(user.join("weasel.custom.yaml")).unwrap(), standard);
    assert_eq!(fs::read(user.join("rabbit.custom.yaml")).unwrap(), rabbit);
}

#[test]
fn bundled_rabbit_theme_is_default_without_overriding_user_preferences() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("data");
    let user = root.path().join("user");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(&user).unwrap();
    let stock = include_str!("../../../../output/data/weasel.yaml");
    fs::write(shared.join("weasel.yaml"), stock).unwrap();
    fs::write(
        shared.join("rabbit.yaml"),
        include_str!("../../../../output/data/rabbit.yaml"),
    )
    .unwrap();
    let profile = Profile::new(&shared, &user, &root.path().join("log"), "Weasel test").unwrap();
    assert!(deployer::frontend::deploy(&profile).unwrap());
    {
        let settings = published_frontend(&user);
        for (key, expected) in [
            ("global_schema", "true"),
            ("style/color_scheme", "win11_light"),
            ("style/color_scheme_dark", "win11_dark"),
            ("style/horizontal", "true"),
            ("style/inline_preedit", "true"),
            ("style/layout/margin_x", "8"),
            ("style/layout/reserve_mark_space", "true"),
            (
                "preset_color_schemes/win11_light/hilited_mark_color",
                "system.accent_dark1",
            ),
            (
                "preset_color_schemes/win11_dark/hilited_mark_color",
                "system.accent_light2",
            ),
            ("preset_color_schemes/win11_light/author", "amzxyz"),
        ] {
            assert_eq!(frontend_text(&settings, key), Some(expected), "{key}");
        }
        assert!(
            settings
                .get("preset_color_schemes")
                .unwrap()
                .as_map()
                .unwrap()
                .contains_key("aqua")
        );
    }
    let standard = "patch:\n  'style/color_scheme': aqua\n  'style/font_point': 20\n";
    let rabbit = "patch:\n  'style/font_point': 21\n  'style/layout/reserve_mark_space': false\n  global_schema: false\n";
    fs::write(user.join("weasel.custom.yaml"), standard).unwrap();
    fs::write(user.join("rabbit.custom.yaml"), rabbit).unwrap();
    assert!(deployer::frontend::deploy(&profile).unwrap());
    let settings = published_frontend(&user);
    assert_eq!(frontend_text(&settings, "global_schema"), Some("false"));
    assert_eq!(frontend_text(&settings, "style/color_scheme"), Some("aqua"));
    assert_eq!(frontend_text(&settings, "style/font_point"), Some("21"));
    assert_eq!(
        frontend_text(&settings, "style/layout/reserve_mark_space"),
        Some("false")
    );
    assert_eq!(
        fs::read_to_string(shared.join("weasel.yaml")).unwrap(),
        stock
    );
    assert_eq!(
        fs::read_to_string(user.join("weasel.custom.yaml")).unwrap(),
        standard
    );
    assert_eq!(
        fs::read_to_string(user.join("rabbit.custom.yaml")).unwrap(),
        rabbit
    );
}

#[test]
#[ignore = "requires the real staged distribution in WEASEL_BUNDLED_DATA_DIR"]
fn staged_rime_ice_deploys_and_types() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let shared = PathBuf::from(std::env::var_os("WEASEL_BUNDLED_DATA_DIR").unwrap());
    let root = tempfile::tempdir().unwrap();
    let user = root.path().join("user");
    let log = root.path().join("log");
    let profile = Profile::new(&shared, &user, &log, "Weasel bundle test").unwrap();
    let start = std::time::Instant::now();
    let mut runtime = deployer::open(profile.settings().unwrap()).unwrap();
    assert!(runtime.deploy_workspace().unwrap());
    assert!(deployer::frontend::deploy(&profile).unwrap());
    eprintln!("Cold bundle deployment: {:?}", start.elapsed());
    {
        let frontend = published_frontend(&user);
        for (key, expected) in [
            ("style/color_scheme", "win11_light"),
            ("style/color_scheme_dark", "win11_dark"),
            ("style/layout/reserve_mark_space", "true"),
        ] {
            assert_eq!(frontend_text(&frontend, key), Some(expected), "{key}");
        }
        // Current Rabbit defaults enable inline preedit globally. The old
        // Firefox-specific workaround is optional, not a required source key.
        let firefox_inline = frontend_text(&frontend, "app_options/firefox.exe/inline_preedit")
            .or(frontend_text(&frontend, "style/inline_preedit"));
        assert_eq!(firefox_inline, Some("true"));
    }
    {
        let config = runtime.user_settings("default", "test").unwrap();
        assert_eq!(
            config.string("menu/page_size").unwrap().as_deref(),
            Some("6")
        );
        assert_eq!(
            config.string("schema_list/@0/schema").unwrap().as_deref(),
            Some("rime_ice")
        );
    }
    drop(runtime);
    let mut traits = rime_api::Traits::new();
    traits
        .set_shared_data_dir(shared.to_str().unwrap())
        .unwrap();
    traits
        .set_prebuilt_data_dir(shared.to_str().unwrap())
        .unwrap();
    traits.set_user_data_dir(user.to_str().unwrap()).unwrap();
    traits.set_log_dir(log.to_str().unwrap()).unwrap();
    traits.set_app_name("rime.weasel.bundle-test").unwrap();
    let engine = rime_api::Engine::new(traits).unwrap();
    let session = engine.create_session().unwrap();
    session.select_schema("rime_ice").unwrap();
    session.set_option("emoji", true).unwrap();
    session.simulate_key_sequence("nihao").unwrap();
    let context = session
        .context()
        .expect("input should create a candidate menu");
    assert_eq!(context.menu_info().num_candidates, 6);
    assert!(
        context
            .menu()
            .candidates
            .iter()
            .any(|candidate| candidate.text == "你好")
    );
    assert!(
        context
            .menu()
            .candidates
            .iter()
            .any(|candidate| candidate.text.contains("👋"))
    );

    // The bundle must use the standalone module in both full and double pinyin.
    for schema in ["rime_ice", "double_pinyin_flypy"] {
        let quotes = engine.create_session().unwrap();
        quotes.select_schema(schema).unwrap();
        for option in ["ascii_mode", "ascii_punct", "full_shape"] {
            quotes.set_option(option, false).unwrap();
        }
        let press = |key_code| {
            quotes.process_key(rime_api::KeyEvent {
                key_code,
                modifiers: 0,
            })
        };
        let quote = |key, expected: &str| {
            assert_eq!(press(key), rime_api::KeyStatus::Accept);
            assert_eq!(quotes.take_commit().unwrap().text(), expected, "{schema}");
        };
        let open = i32::from(b'{');
        let close = i32::from(b'}');
        for (key, expected) in [(open, "「"), (open, "『"), (close, "』"), (close, "」")] {
            quote(key, expected);
        }
        quote(open, "「");
        // Backspace is handed back to the host, but undoes the tracked mark.
        assert_eq!(press(0xff08), rime_api::KeyStatus::Pass);
        quote(open, "「");
        quote(open, "『");
        // Moving the host caret invalidates the quote stack.
        assert_eq!(press(0xff51), rime_api::KeyStatus::Pass);
        quote(close, "」");
        quotes.set_option("ascii_mode", true).unwrap();
        let _ = press(open);
        if let Some(commit) = quotes.take_commit() {
            assert!(!commit.text().contains(['「', '『']));
        }
    }
}

#[test]
fn input_behavior_routes_rabbit_and_upstream_settings_independently() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    let user = root.path().join("user");
    fs::create_dir(&shared).unwrap();
    fs::create_dir(&user).unwrap();
    fs::write(
        shared.join("weasel.yaml"),
        "config_version: '1.0'\nglobal_ascii: false\n",
    )
    .unwrap();
    fs::write(shared.join("rabbit.yaml"), "__include: build/.rabbit/weasel-base.custom:/\nrabbit_config_version: '1'\n__patch:\n  - weasel.custom:/patch?\n  - rabbit.custom:/patch?\nglobal_schema: true\n").unwrap();
    let profile = Profile::new(
        &shared,
        &user,
        &root.path().join("log"),
        "Weasel behavior test",
    )
    .unwrap();
    {
        assert!(deployer::frontend::deploy(&profile).unwrap());
    }
    assert_eq!(
        crate::behavior::read(&profile).unwrap(),
        crate::InputBehavior {
            rabbit_available: true,
            global_ascii: false,
            global_schema: true,
            discard_preedit_on_external_termination: false,
        }
    );
    crate::behavior::set(&profile, crate::BehaviorOption::GlobalAscii, true).unwrap();
    crate::behavior::set(&profile, crate::BehaviorOption::GlobalSchema, false).unwrap();
    crate::behavior::set(
        &profile,
        crate::BehaviorOption::DiscardExternalPreedit,
        true,
    )
    .unwrap();
    assert_eq!(
        crate::behavior::read(&profile).unwrap(),
        crate::InputBehavior {
            rabbit_available: true,
            global_ascii: true,
            global_schema: false,
            discard_preedit_on_external_termination: true,
        }
    );
    let stock = fs::read_to_string(user.join("weasel.custom.yaml")).unwrap();
    let rabbit = fs::read_to_string(user.join("rabbit.custom.yaml")).unwrap();
    assert!(stock.contains("global_ascii") && !stock.contains("global_schema"));
    assert!(rabbit.contains("global_schema") && !rabbit.contains("global_ascii"));
    assert!(
        rabbit.contains("discard_preedit_on_external_termination")
            && !stock.contains("discard_preedit_on_external_termination")
    );
    crate::behavior::set(
        &profile,
        crate::BehaviorOption::DiscardExternalPreedit,
        false,
    )
    .unwrap();
    assert!(
        !crate::behavior::read(&profile)
            .unwrap()
            .discard_preedit_on_external_termination
    );
}

#[test]
fn missing_rabbit_source_uses_stock_settings_and_preserves_inactive_patch() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    let user = root.path().join("user");
    fs::create_dir(&shared).unwrap();
    fs::create_dir(&user).unwrap();
    fs::write(shared.join("weasel.yaml"), "config_version: '1.0'\nstyle:\n  color_scheme: paper\n  font_point: 12\n  display_tray_icon: true\npreset_color_schemes:\n  paper:\n    name: Paper\n    back_color: 0xffffff\n  dusk:\n    name: Dusk\n").unwrap();
    let stock_path = user.join("weasel.custom.yaml");
    let rabbit_path = user.join("rabbit.custom.yaml");
    let source = shared.join("rabbit.yaml");
    let compiled = user.join("build/rabbit.yaml");
    let stock = "patch:\n  style/color_scheme: dusk\n  style/color_scheme_dark: paper\n  style/display_tray_icon: false\n  style/font_point: 23\n";
    let rabbit =
        "patch:\n  style/color_scheme: paper\n  style/font_point: 29\n  global_schema: true\n";
    fs::write(&stock_path, stock).unwrap();
    fs::write(&rabbit_path, rabbit).unwrap();
    let profile = Profile::new(&shared, &user, &root.path().join("log"), "Weasel test").unwrap();
    let deploy = || {
        assert!(deployer::frontend::deploy(&profile).unwrap());
    };
    let assert_stock = || {
        let themes = read_themes(&profile).unwrap();
        assert_eq!(themes.light.as_deref(), Some("dusk"));
        assert_eq!(themes.dark.as_deref(), Some("paper"));
        assert_eq!(themes.available.len(), 2);
        let style = crate::style::read(&profile).unwrap();
        assert!(!style.rabbit_available);
        let extension = crate::style::style_fields()
            .find(|field| field.rabbit_extension())
            .unwrap();
        assert!(!style.supports(extension));
        for value in ["true", "false"] {
            assert!(matches!(
                crate::style::apply(
                    &profile,
                    &style,
                    &std::collections::BTreeMap::from([(extension.key.into(), value.into())])
                ),
                Err(Error::RabbitUnavailable)
            ));
        }
        assert_eq!(style.values["style/font_point"].as_deref(), Some("23"));
        assert_eq!(
            style.values["style/display_tray_icon"].as_deref(),
            Some("false")
        );
        let theme = crate::theme::read(&profile, "paper").unwrap();
        assert_eq!(theme.name, "Paper");
        assert!(!theme.rabbit_available);
        assert!(matches!(
            crate::theme::apply(
                &profile,
                &theme,
                &std::collections::BTreeMap::from([("back_color".into(), "system.accent".into())])
            ),
            Err(Error::RabbitUnavailable)
        ));
        assert!(!theme.valid_color("system.accent"));
        assert!(theme.valid_color("0x123456"));
        assert!(!theme.preview.rabbit_available());
        let behavior = crate::behavior::read(&profile).unwrap();
        assert!(!behavior.global_schema);
        assert!(!behavior.supports(crate::BehaviorOption::GlobalSchema));
        assert!(behavior.supports(crate::BehaviorOption::GlobalAscii));
        for value in [true, false] {
            assert!(matches!(
                crate::behavior::set(&profile, crate::BehaviorOption::GlobalSchema, value),
                Err(Error::RabbitUnavailable)
            ));
        }
    };
    deploy();
    assert!(!compiled.exists());
    assert_stock();
    assert_eq!(fs::read_to_string(&stock_path).unwrap(), stock);
    assert_eq!(fs::read_to_string(&rabbit_path).unwrap(), rabbit);
    fs::write(&source, RABBIT_FRONTEND_FIXTURE).unwrap();
    deploy();
    assert!(compiled.exists());
    assert_eq!(
        read_themes(&profile).unwrap().light.as_deref(),
        Some("paper")
    );
    assert!(crate::behavior::read(&profile).unwrap().global_schema);
    assert!(crate::behavior::read(&profile).unwrap().rabbit_available);
    assert!(crate::style::read(&profile).unwrap().rabbit_available);
    assert!(
        crate::theme::read(&profile, "paper")
            .unwrap()
            .rabbit_available
    );
    // A damaged derived cache must not mask a valid source configuration.
    fs::write(&compiled, "{}\n").unwrap();
    assert!(crate::behavior::read(&profile).unwrap().rabbit_available);
    assert_eq!(
        read_themes(&profile).unwrap().light.as_deref(),
        Some("paper")
    );
    deploy();
    assert!(crate::behavior::read(&profile).unwrap().global_schema);
    // A stale overlay is present, but no longer has a source.
    fs::remove_file(&source).unwrap();
    deploy();
    assert_stock();
    assert_eq!(fs::read_to_string(&stock_path).unwrap(), stock);
    assert_eq!(fs::read_to_string(&rabbit_path).unwrap(), rabbit);
    assert!(crate::behavior::set(&profile, crate::BehaviorOption::GlobalSchema, true).is_err());
    assert_eq!(fs::read_to_string(&stock_path).unwrap(), stock);
    assert_eq!(fs::read_to_string(&rabbit_path).unwrap(), rabbit);
    write_themes(&profile, Some("paper"), Some("dusk")).unwrap();
    assert_eq!(read_themes(&profile).unwrap().dark.as_deref(), Some("dusk"));
    assert_eq!(fs::read_to_string(&rabbit_path).unwrap(), rabbit);
    let edit = crate::theme::read(&profile, "paper").unwrap();
    crate::theme::apply(
        &profile,
        &edit,
        &std::collections::BTreeMap::from([("back_color".into(), "0x123456".into())]),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&rabbit_path).unwrap(), rabbit);
    let style = crate::style::read(&profile).unwrap();
    crate::style::apply(
        &profile,
        &style,
        &std::collections::BTreeMap::from([("style/font_point".into(), "24".into())]),
    )
    .unwrap();
    assert_eq!(
        crate::style::read(&profile).unwrap().values["style/font_point"].as_deref(),
        Some("24")
    );
    crate::behavior::set(&profile, crate::BehaviorOption::GlobalAscii, true).unwrap();
    assert!(crate::behavior::read(&profile).unwrap().global_ascii);
    assert_eq!(fs::read_to_string(&rabbit_path).unwrap(), rabbit);
    // Restore a source in the user directory instead of shared data.
    fs::write(user.join("rabbit.yaml"), RABBIT_FRONTEND_FIXTURE).unwrap();
    deploy();
    assert!(crate::behavior::read(&profile).unwrap().global_schema);
    assert_eq!(fs::read_to_string(&rabbit_path).unwrap(), rabbit);
}

#[test]
fn experimental_backend_is_a_rabbit_only_patch() {
    use crate::{RenderBackend, VelloGpuBackend};
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    let user = root.path().join("user");
    fs::create_dir(&shared).unwrap();
    fs::create_dir(&user).unwrap();
    fs::write(
        shared.join("weasel.yaml"),
        "config_version: '1.0'\nglobal_ascii: false\n",
    )
    .unwrap();
    fs::write(shared.join("rabbit.yaml"), "__include: build/.rabbit/weasel-base.custom:/\nrabbit_config_version: '1'\n__patch:\n  - weasel.custom:/patch?\n  - rabbit.custom:/patch?\nexperimental:\n  render_backend: d2d\n").unwrap();
    let original = "patch:\n  global_ascii: true\n";
    fs::write(user.join("weasel.custom.yaml"), original).unwrap();
    let profile = Profile::new(
        &shared,
        &user,
        &root.path().join("log"),
        "Weasel experimental backend test",
    )
    .unwrap();
    {
        assert!(deployer::frontend::deploy(&profile).unwrap());
    }
    assert_eq!(
        crate::experimental::read(&profile).unwrap().renderer,
        RenderBackend::D2d
    );
    assert!(
        !crate::experimental::read(&profile)
            .unwrap()
            .independent_rendering
    );
    crate::experimental::set_independent_rendering(&profile, true).unwrap();
    assert!(
        !crate::experimental::read(&profile)
            .unwrap()
            .disable_render_fallback
    );
    crate::experimental::set_disable_render_fallback(&profile, true).unwrap();
    assert!(
        crate::experimental::read(&profile)
            .unwrap()
            .disable_render_fallback
    );
    crate::experimental::set_disable_render_fallback(&profile, false).unwrap();
    assert!(
        !crate::experimental::read(&profile)
            .unwrap()
            .disable_render_fallback
    );

    assert!(
        crate::experimental::read(&profile)
            .unwrap()
            .independent_rendering
    );
    crate::experimental::set_render_backend(&profile, RenderBackend::Vello).unwrap();
    assert_eq!(
        crate::experimental::read(&profile).unwrap().renderer,
        RenderBackend::Vello
    );
    assert!(
        fs::read_to_string(user.join("rabbit.custom.yaml"))
            .unwrap()
            .contains("experimental/render_backend")
    );
    assert_eq!(
        fs::read_to_string(user.join("weasel.custom.yaml")).unwrap(),
        original
    );
    assert_eq!(
        crate::experimental::read(&profile).unwrap().gpu,
        VelloGpuBackend::Auto
    );
    for gpu in [
        VelloGpuBackend::Dx12,
        VelloGpuBackend::Vulkan,
        VelloGpuBackend::Auto,
    ] {
        crate::experimental::set_vello_gpu_backend(&profile, gpu).unwrap();
        let preferences = crate::experimental::read(&profile).unwrap();
        assert_eq!(preferences.gpu, gpu);
        assert_eq!(preferences.renderer, RenderBackend::Vello);
    }
    assert!(
        fs::read_to_string(user.join("rabbit.custom.yaml"))
            .unwrap()
            .contains("experimental/vello_gpu_backend")
    );
    crate::experimental::set_vello_gpu_backend(&profile, VelloGpuBackend::Vulkan).unwrap();
    use crate::{D2dDevicePreference, RendererPriority};
    assert_eq!(
        crate::experimental::read(&profile)
            .unwrap()
            .renderer_priority,
        RendererPriority::AboveNormal
    );
    for priority in [
        RendererPriority::Normal,
        RendererPriority::High,
        RendererPriority::AboveNormal,
    ] {
        crate::experimental::set_renderer_priority(&profile, priority).unwrap();
        assert_eq!(
            crate::experimental::read(&profile)
                .unwrap()
                .renderer_priority,
            priority
        );
    }
    assert!(
        fs::read_to_string(user.join("rabbit.custom.yaml"))
            .unwrap()
            .contains("experimental/renderer_priority")
    );
    assert_eq!(
        crate::experimental::read(&profile).unwrap().d2d_device,
        D2dDevicePreference::CpuFirst
    );
    crate::experimental::set_d2d_device_preference(&profile, D2dDevicePreference::GpuFirst)
        .unwrap();
    assert_eq!(
        crate::experimental::read(&profile).unwrap().d2d_device,
        D2dDevicePreference::GpuFirst
    );
    crate::experimental::set_d2d_device_preference(&profile, D2dDevicePreference::CpuFirst)
        .unwrap();
    crate::experimental::set_render_backend(&profile, RenderBackend::D2d).unwrap();
    let prefs = crate::experimental::read(&profile).unwrap();
    assert_eq!(prefs.d2d_device, D2dDevicePreference::CpuFirst);
    assert_eq!(prefs.gpu, VelloGpuBackend::Vulkan);
    crate::experimental::set_render_backend(&profile, RenderBackend::Vello).unwrap();
    assert_eq!(
        crate::experimental::read(&profile).unwrap().d2d_device,
        D2dDevicePreference::CpuFirst
    );
    assert!(
        crate::experimental::read(&profile)
            .unwrap()
            .rabbit_available
    );
    crate::experimental::set_independent_rendering(&profile, false).unwrap();
    let preferences = crate::experimental::read(&profile).unwrap();
    assert!(!preferences.independent_rendering);
    assert_eq!(preferences.renderer, RenderBackend::Vello);
    let rabbit_patch = fs::read(user.join("rabbit.custom.yaml")).unwrap();
    let source = shared.join("rabbit.yaml");
    let source_bytes = fs::read(&source).unwrap();
    fs::remove_file(&source).unwrap();
    // An orphaned compiled overlay must not activate experimental settings.
    let unavailable = crate::experimental::read(&profile).unwrap();
    assert_eq!(unavailable, crate::RenderPreferences::default());
    assert!(matches!(
        crate::experimental::set_independent_rendering(&profile, true),
        Err(Error::RabbitUnavailable)
    ));
    assert!(matches!(
        crate::experimental::set_disable_render_fallback(&profile, true),
        Err(Error::RabbitUnavailable)
    ));
    for renderer in [RenderBackend::D2d, RenderBackend::Vello] {
        assert!(matches!(
            crate::experimental::set_render_backend(&profile, renderer),
            Err(Error::RabbitUnavailable)
        ));
    }
    for gpu in [
        VelloGpuBackend::Auto,
        VelloGpuBackend::Dx12,
        VelloGpuBackend::Vulkan,
    ] {
        assert!(matches!(
            crate::experimental::set_vello_gpu_backend(&profile, gpu),
            Err(Error::RabbitUnavailable)
        ));
    }
    assert!(matches!(
        crate::experimental::set_renderer_priority(&profile, RendererPriority::Normal),
        Err(Error::RabbitUnavailable)
    ));
    assert!(matches!(
        crate::experimental::set_d2d_device_preference(&profile, D2dDevicePreference::GpuFirst),
        Err(Error::RabbitUnavailable)
    ));
    assert_eq!(
        fs::read(user.join("rabbit.custom.yaml")).unwrap(),
        rabbit_patch
    );
    assert_eq!(
        fs::read_to_string(user.join("weasel.custom.yaml")).unwrap(),
        original
    );
    fs::write(source, source_bytes).unwrap();
    {
        assert!(deployer::frontend::deploy(&profile).unwrap());
    }
    assert!(
        crate::experimental::read(&profile)
            .unwrap()
            .rabbit_available
    );
    assert_eq!(
        crate::experimental::read(&profile).unwrap().renderer,
        RenderBackend::Vello
    );
    crate::experimental::set_render_backend(&profile, RenderBackend::D2d).unwrap();
    assert_eq!(
        crate::experimental::read(&profile).unwrap().gpu,
        VelloGpuBackend::Vulkan
    );
    assert_eq!(
        crate::experimental::read(&profile).unwrap().renderer,
        RenderBackend::D2d
    );
    assert_eq!(
        fs::read_to_string(user.join("weasel.custom.yaml")).unwrap(),
        original
    );
}

/// Run the existing headless frontend setter in an actual separate process,
/// exactly as Settings/CLI does while the input service holds a live session.
#[test]
#[ignore = "child process for isolated frontend reload fixture"]
fn frontend_reload_child() {
    let root = std::env::var_os("WEASEL_FRONTEND_RELOAD_FIXTURE").expect("isolated fixture root");
    let root = PathBuf::from(root);
    let profile = Profile::new(
        &root.join("shared"),
        &root.join("user"),
        &root.join("log"),
        "Weasel frontend reload test",
    )
    .unwrap();
    crate::experimental::set_independent_rendering(&profile, true).unwrap();
    crate::experimental::set_render_backend(&profile, crate::RenderBackend::Vello).unwrap();
    crate::experimental::set_vello_gpu_backend(&profile, crate::VelloGpuBackend::Vulkan).unwrap();
}

#[test]
fn frontend_only_deployment_preserves_live_input_session() {
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    let user = root.path().join("user");
    let log = root.path().join("log");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(&user).unwrap();
    for (name, data) in [
        (
            "default.yaml",
            include_str!("../../../weasel-engine/testdata/default.yaml"),
        ),
        (
            "fixture.schema.yaml",
            include_str!("../../../weasel-engine/testdata/fixture.schema.yaml"),
        ),
        (
            "fixture.dict.yaml",
            include_str!("../../../weasel-engine/testdata/fixture.dict.yaml"),
        ),
        (
            "weasel.yaml",
            "config_version: '1.0'\nstyle:\n  font_point: 17\n",
        ),
        ("rabbit.yaml", RABBIT_FRONTEND_FIXTURE),
    ] {
        fs::write(shared.join(name), data).unwrap();
    }
    let profile = Profile::new(&shared, &user, &log, "Weasel frontend reload test").unwrap();
    {
        let mut deployer = deployer::open(profile.settings().unwrap()).unwrap();
        assert!(deployer.deploy_workspace().unwrap());
        assert!(deployer::frontend::deploy(&profile).unwrap());
    }
    let mut traits = rime_api::Traits::new();
    traits
        .set_shared_data_dir(shared.to_str().unwrap())
        .unwrap();
    traits.set_user_data_dir(user.to_str().unwrap()).unwrap();
    traits.set_log_dir(log.to_str().unwrap()).unwrap();
    traits
        .set_distribution_name("Weasel frontend reload test")
        .unwrap();
    traits.set_distribution_code_name("Weasel").unwrap();
    traits.set_distribution_version("1.0").unwrap();
    traits.set_app_name("rime.weasel.test").unwrap();
    let engine = rime_api::Engine::new(traits).unwrap();
    let session = engine.create_session().unwrap();
    session.select_schema("fixture").unwrap();
    assert_eq!(
        session.process_key(rime_api::KeyEvent::new(i32::from(b'a'), 0)),
        rime_api::KeyStatus::Accept
    );
    let input = session.input_state().unwrap();
    assert_eq!(input.text, "a");
    let id = session.id();
    let config = published_frontend(&user);
    assert_ne!(
        frontend_text(&config, "experimental/render_backend"),
        Some("vello")
    );

    // Snapshots of compiled scheme and dictionary files must remain unchanged.
    let files = fs::read_dir(user.join("build"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.is_file() && p.file_name().unwrap() != "rabbit.yaml")
        .map(|p| {
            let modified = fs::metadata(&p).unwrap().modified().unwrap();
            let data = fs::read(&p).unwrap();
            (p, modified, data)
        })
        .collect::<Vec<_>>();
    assert!(
        files
            .iter()
            .any(|(p, _, _)| p == &native_cache(&user, "fixture", true))
    );
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "config::tests::frontend_reload_child",
            "--ignored",
            "--nocapture",
        ])
        .env("WEASEL_FRONTEND_RELOAD_FIXTURE", root.path())
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
    assert_eq!(session.id(), id);
    assert_eq!(session.input_state().unwrap(), input);
    assert_eq!(session.current_schema_id().unwrap(), "fixture");
    let config = published_frontend(&user);
    assert_eq!(
        frontend_text(&config, "experimental/render_backend"),
        Some("vello")
    );
    assert_eq!(
        frontend_text(&config, "experimental/vello_gpu_backend"),
        Some("vulkan")
    );
    for (p, modified, data) in files {
        assert_eq!(
            fs::metadata(&p).unwrap().modified().unwrap(),
            modified,
            "{p:?}"
        );
        assert_eq!(fs::read(&p).unwrap(), data, "{p:?}");
    }
    assert_eq!(
        session.process_key(rime_api::KeyEvent::new(i32::from(b'b'), 0)),
        rime_api::KeyStatus::Accept
    );
    assert_eq!(session.input_state().unwrap().text, "ab");
}

/// Reconstruct only the original declarative entry point, leaving the actual
/// bundled defaults intact for the native differential oracle.
fn legacy_rabbit_defaults(source: &str) -> String {
    const MARKER: &str = "rabbit_defaults_format: overlay";
    if !source.lines().any(|line| line == MARKER) {
        return source.to_owned();
    }
    let defaults: String = source
        .split_inclusive('\n')
        .filter(|line| line.trim_end_matches(['\r', '\n']) != MARKER)
        .collect();
    format!(
        "__include: build/.rabbit/weasel-base.custom:/\n{defaults}\n__patch:\n  - weasel.custom:/patch?\n  - rabbit.custom:/patch?\n"
    )
}

#[test]
fn standalone_frontend_compiler_matches_native_distribution_and_patches() {
    use crate::frontend_snapshot::FrontendSnapshot;
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    let user = root.path().join("user");
    fs::create_dir(&shared).unwrap();
    fs::create_dir(&user).unwrap();
    fs::write(
        shared.join("weasel.yaml"),
        include_str!("../../../../output/data/weasel.yaml"),
    )
    .unwrap();
    fs::write(
        shared.join("rabbit.yaml"),
        include_str!("../../../../output/data/rabbit.yaml"),
    )
    .unwrap();
    fs::write(user.join("weasel.custom.yaml"), "patch:\n  style/font_point: 23\n  style/comment_font_face: 'Emoji, Microsoft YaHei'\n  app_options/editor.exe/ascii_mode: true\n").unwrap();
    fs::write(
        user.join("rabbit.custom.yaml"),
        "patch:\n  style/font_point: 25\n  experimental/independent_rendering: true\n",
    )
    .unwrap();
    let profile = Profile::new(&shared, &user, &root.path().join("log"), "Weasel test").unwrap();
    let snapshot = FrontendSnapshot::compile(&shared, &user).unwrap();
    let stock = FrontendSnapshot::compile_stock(&shared, &user).unwrap();
    snapshot.publish(&user).unwrap();
    assert!(user.join("build/rabbit.yaml").is_file());
    assert!(!user.join("build/weasel.yaml").exists());
    fs::write(
        shared.join("rabbit.yaml"),
        legacy_rabbit_defaults(include_str!("../../../../output/data/rabbit.yaml")),
    )
    .unwrap();
    let mut runtime = deployer::open(profile.settings().unwrap()).unwrap();
    assert!(
        runtime
            .deploy_config_file("weasel.yaml", "config_version")
            .unwrap()
    );
    assert!(
        crate::frontend_deploy::compile_rabbit(&shared, &user, |file, key| runtime
            .deploy_config_file(file, key))
        .unwrap()
    );
    let native_settings = runtime.user_settings("rabbit", "oracle").unwrap();
    assert_eq!(
        crate::PreviewSnapshot::read(&native_settings, "win11_light").unwrap(),
        crate::PreviewSnapshot::read_frontend(snapshot.effective(), "win11_light").unwrap()
    );
    drop(native_settings);
    drop(runtime);
    {
        let engine = open_native_oracle(&profile);
        for (name, expected) in [
            ("weasel", stock.effective()),
            ("rabbit", snapshot.effective()),
        ] {
            native_cache(&user, name, false);
            let config = engine.open_config(name).unwrap().unwrap();
            assert_eq!(native_tree(&config, ""), *expected, "{name}");
        }
    }
    let mut runtime = deployer::open(profile.settings().unwrap()).unwrap();
    // Downgrading keeps the original source names available to the native deployer.
    let stock_cache = native_cache(&user, "weasel", false);
    let original_stock = fs::read(&stock_cache).unwrap();
    snapshot.publish(&user).unwrap();
    assert_eq!(fs::read(&stock_cache).unwrap(), original_stock);
    assert!(
        runtime
            .deploy_config_file("weasel.yaml", "config_version")
            .unwrap()
    );
    let downgraded = runtime.user_settings("weasel", "oracle").unwrap();
    assert_eq!(downgraded.integer("style/font_point").unwrap(), Some(23));
}

#[test]
#[ignore = "advisory frontend compile A/B; run explicitly"]
fn frontend_compiler_ab_benchmark() {
    use crate::frontend_snapshot::FrontendSnapshot;
    use std::time::{Duration, Instant, UNIX_EPOCH};
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    let native_shared = root.path().join("native-shared");
    let native_user = root.path().join("native");
    let rust_user = root.path().join("rust");
    for path in [&shared, &native_shared, &native_user, &rust_user] {
        fs::create_dir(path).unwrap();
    }
    fs::write(
        shared.join("weasel.yaml"),
        include_str!("../../../../output/data/weasel.yaml"),
    )
    .unwrap();
    fs::write(
        shared.join("rabbit.yaml"),
        include_str!("../../../../output/data/rabbit.yaml"),
    )
    .unwrap();
    fs::copy(
        shared.join("weasel.yaml"),
        native_shared.join("weasel.yaml"),
    )
    .unwrap();
    fs::write(
        native_shared.join("rabbit.yaml"),
        legacy_rabbit_defaults(include_str!("../../../../output/data/rabbit.yaml")),
    )
    .unwrap();
    let profile = Profile::new(
        &native_shared,
        &native_user,
        &root.path().join("log"),
        "Weasel test",
    )
    .unwrap();
    let mut runtime = deployer::open(profile.settings().unwrap()).unwrap();
    let mut native = || {
        assert!(
            runtime
                .deploy_config_file("weasel.yaml", "config_version")
                .unwrap()
        );
        assert!(
            crate::frontend_deploy::compile_rabbit(&native_shared, &native_user, |file, key| {
                runtime.deploy_config_file(file, key)
            })
            .unwrap()
        );
    };
    let rust = || {
        FrontendSnapshot::compile(&shared, &rust_user)
            .unwrap()
            .publish(&rust_user)
            .unwrap()
    };
    native();
    rust();
    let mut report = |label: &str, changed: bool| {
        let mut old = Vec::new();
        let mut new = Vec::new();
        for i in 0..30 {
            if changed {
                let value = format!("patch:\n  style/font_point: {}\n", 12 + i % 8);
                for user in [&native_user, &rust_user] {
                    let path = user.join("weasel.custom.yaml");
                    fs::write(&path, &value).unwrap();
                    fs::OpenOptions::new()
                        .write(true)
                        .open(path)
                        .unwrap()
                        .set_modified(UNIX_EPOCH + Duration::from_secs(1_800_000_000 + i))
                        .unwrap();
                }
            }
            let mut sample = |old_first| {
                if old_first {
                    let start = Instant::now();
                    native();
                    old.push(start.elapsed().as_micros());
                    let start = Instant::now();
                    rust();
                    new.push(start.elapsed().as_micros());
                } else {
                    let start = Instant::now();
                    rust();
                    new.push(start.elapsed().as_micros());
                    let start = Instant::now();
                    native();
                    old.push(start.elapsed().as_micros());
                }
            };
            sample(i % 2 == 0);
        }
        old.sort_unstable();
        new.sort_unstable();
        eprintln!(
            "frontend-ab {label}: native p50={}us p95={}us; rust p50={}us p95={}us",
            old[15], old[28], new[15], new[28]
        );
    };
    report("unchanged", false);
    report("changed", true);
}

#[test]
#[ignore = "requires explicit frontend source directories; reads original sources only"]
fn real_frontend_profile_native_ab() {
    use crate::frontend_snapshot::FrontendSnapshot;
    let _runtime = RUNTIME_TEST.lock().unwrap();
    let actual_user =
        PathBuf::from(std::env::var_os("WEASEL_FRONTEND_USER_DIR").expect("user source directory"));
    let actual_shared = PathBuf::from(
        std::env::var_os("WEASEL_FRONTEND_SHARED_DIR").expect("shared source directory"),
    );
    let snapshot = FrontendSnapshot::compile(&actual_shared, &actual_user).unwrap();
    let stock = FrontendSnapshot::compile_stock(&actual_shared, &actual_user).unwrap();
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join("shared");
    let user = root.path().join("user");
    fs::create_dir(&shared).unwrap();
    fs::create_dir(&user).unwrap();
    let mut copied = 0;
    for resource in snapshot.dependencies().union(stock.dependencies()) {
        let relative = PathBuf::from(format!("{resource}.yaml"));
        assert!(
            relative
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_))),
            "invalid fixture resource path"
        );
        for (source, dest) in [(&actual_user, &user), (&actual_shared, &shared)] {
            let from = source.join(&relative);
            if from.is_file() {
                let to = dest.join(&relative);
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                fs::copy(from, to).unwrap();
                copied += 1;
            }
        }
    }
    // Native librime sees the legacy entry format, not the application marker.
    for dir in [&shared, &user] {
        let path = dir.join("rabbit.yaml");
        if path.is_file() {
            let raw = fs::read_to_string(&path).unwrap();
            fs::write(&path, legacy_rabbit_defaults(&raw)).unwrap();
        }
    }
    let profile = Profile::new(&shared, &user, &root.path().join("log"), "Weasel test").unwrap();
    let mut runtime = deployer::open(profile.settings().unwrap()).unwrap();
    assert!(
        runtime
            .deploy_config_file("weasel.yaml", "config_version")
            .unwrap()
    );
    if snapshot.rabbit().is_some() {
        assert!(
            crate::frontend_deploy::compile_rabbit(&shared, &user, |file, key| runtime
                .deploy_config_file(file, key))
            .unwrap()
        );
    }
    drop(runtime);
    let engine = open_native_oracle(&profile);
    let normalize = |name: &str| {
        native_cache(&user, name, false);
        native_tree(&engine.open_config(name).unwrap().unwrap(), "")
    };
    assert!(
        normalize("weasel") == *stock.effective(),
        "stock source tree mismatch"
    );
    if let Some(rabbit) = snapshot.rabbit() {
        assert!(
            normalize("rabbit") == *rabbit,
            "Rabbit source tree mismatch"
        );
    }
    eprintln!(
        "frontend profile: {copied} source resources, {} compiled trees matched native oracle",
        1 + usize::from(snapshot.rabbit().is_some())
    );
}
