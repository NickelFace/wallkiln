// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wallkiln-mcp-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    dir
}

fn server(dir: &Path) -> Server {
    Server { root: dir.join("library"), dir: dir.join("work"), job: None, designs: Default::default(), guest: None, key: guests::hash("k") }
}

fn yes(folders: &[PathBuf]) -> Allowed {
    Allowed { on: true, keys: vec![guests::Key::of("T", "k")], folders: folders.to_vec() }
}

/// What a tool answers, or why it does not.
fn ask(server: &mut Server, allowed: &Allowed, name: &str, args: Value) -> Result<Value, String> {
    match server.call(name, args.as_object().unwrap(), allowed) {
        Ok(Said::Data(v)) => Ok(v),
        Ok(Said::Text(t)) => Ok(t.into()),
        Ok(Said::Picture(p, _)) => Ok(p.len().into()),
        Err(e) => Err(format!("{e:#}")),
    }
}

#[test]
fn both_ways_of_the_protocol_are_spoken() {
    let tmp = temp("protocol");
    let mut s = server(&tmp);
    let input = [
        r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "",
        r#"{"jsonrpc":"2.0","id":"a","method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2099-01-01"}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"resources/list"}"#,
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"delete_wallpaper"}}"#,
        "{not json",
        r#"{"jsonrpc":"2.0","id":7,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
        r#"{"jsonrpc":"2.0","id":8,"method":"ping"}"#,
    ]
    .join("\n");
    let mut out = Vec::new();
    s.serve(input.as_bytes(), &mut out).unwrap();
    let a: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(a.len(), 10, "a notification and an empty line get no answer");
    assert_eq!(a[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!((&a[1]["id"], a[1]["result"].get("resultType")), (&json!("a"), None));
    assert_eq!(a[2]["result"]["supportedVersions"], json!(["2026-07-28"]));
    let modern = &a[3]["result"];
    assert_eq!((&modern["resultType"], &modern["cacheScope"]), (&json!("complete"), &json!("public")));
    assert_eq!(modern["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "wallkiln");
    assert_eq!((&a[4]["error"]["code"], &a[4]["error"]["data"]["requested"]), (&json!(-32022), &json!("2099-01-01")));
    assert_eq!(a[5]["error"]["code"], -32601);
    assert_eq!(a[6]["error"]["code"], -32602);
    assert_eq!(a[7]["error"]["code"], -32700);
    assert_eq!(a[8]["result"]["protocolVersion"], LEGACY[0]);
    assert_eq!(a[9]["result"], json!({}));
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn nothing_works_until_the_user_turns_it_on() {
    let tmp = temp("off");
    let mut s = server(&tmp);
    let off = Allowed { on: false, keys: vec![guests::Key::of("T", "k")], folders: vec![tmp.join("in")] };
    for tool in tools() {
        assert_eq!(ask(&mut s, &off, tool["name"].as_str().unwrap(), json!({})), Err(OFF.to_owned()));
    }
    assert!(!crate::config::Config::default().ai, "it is off at first");
    assert!(!toml::from_str::<crate::config::Config>("sound = true").unwrap().ai, "also after an update");
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn files_are_used_only_in_the_folders_of_the_user() {
    let tmp = temp("folders");
    let allowed = yes(&[tmp.join("in")]);
    for f in ["in/a.png", "out/secret.png", "in-other.png"] {
        std::fs::write(tmp.join(f), b"x").unwrap();
    }
    let at = |p: &str| tmp.join(p).to_string_lossy().into_owned();
    assert!(allowed.inside(&at("in/a.png")).is_ok());
    for p in
        [at("out/secret.png"), at("in/../out/secret.png"), at("in-other.png"), at("in/missing.png"), at("out"), "a.png".into(), "".into()]
    {
        assert!(allowed.inside(&p).is_err(), "{p}");
    }
    // A missing file outside sounds the same as one that is there.
    let why = |p: &str| allowed.inside(&at(p)).unwrap_err().to_string().replace(&at(p), "");
    assert_eq!(why("out/secret.png"), why("out/nothing.png"));
    assert!(yes(&[]).inside(&at("in/a.png")).is_err());

    let mut s = server(&tmp);
    assert!(ask(&mut s, &allowed, "import_file", json!({"path": at("out/secret.png")})).is_err());
    assert!(!tmp.join("library").exists());
    ask(&mut s, &allowed, "start_design", json!({})).unwrap();
    assert!(ask(&mut s, &allowed, "add_file", json!({"design": "d1", "path": at("out/secret.png")})).is_err());
    assert_eq!(ask(&mut s, &allowed, "add_file", json!({"design": "d1", "path": at("in/a.png")})).unwrap()["file"], "a.png");

    assert!(new_file(&at("in/new.zip"), "zip", &allowed).is_ok());
    std::fs::write(tmp.join("in/old.zip"), b"old").unwrap();
    for p in ["in/old.zip", "out/new.zip", "in/new.exe", "in/a.txt:b.zip", "in/none/new.zip"] {
        assert!(new_file(&at(p), "zip", &allowed).is_err(), "{p}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(tmp.join("out"), tmp.join("in/link")).unwrap();
        assert!(allowed.inside(&at("in/link/secret.png")).is_err());
    }
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn arguments_are_checked() {
    let of = |v: Value| v.as_object().unwrap().clone();
    assert!(check_args("apply_wallpaper", &of(json!({"wallpaper": "x"}))).is_ok());
    for (args, why) in [
        (json!({}), "\"wallpaper\" is missing"),
        (json!({"wallpaper": 5}), "must be of the type string"),
        (json!({"wallpaper": "x", "screen": 1.5}), "must be of the type integer"),
        (json!({"wallpaper": "x", "allow_program": true}), "has no \"allow_program\""),
    ] {
        let said = check_args("apply_wallpaper", &of(args)).unwrap_err().to_string();
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn there_is_no_tool_for_what_is_the_users_own() {
    let names: Vec<String> = tools().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect();
    for name in &names {
        assert!(!["delete", "internet", "program", "trash", "rename", "allow"].iter().any(|w| name.contains(w)), "{name}");
        assert_eq!(names.iter().filter(|n| *n == name).count(), 1);
    }
    for t in tools() {
        let known = &t["inputSchema"]["properties"];
        for r in t["inputSchema"]["required"].as_array().unwrap() {
            assert!(known.get(r.as_str().unwrap()).is_some(), "{t}");
        }
    }
}

#[test]
fn wallpapers_are_found_by_id_and_title() {
    let one = |id: &str, title: &str| Listed { folder: PathBuf::from(format!("/l/{id}")), id: id.into(), title: title.into() };
    let all = || vec![one("1", "Rain"), one("2", "Snow"), one("3", "snow"), one("Snow", "Other")];
    assert_eq!(pick(all(), "2").unwrap().id, "2");
    assert_eq!(pick(all(), "rain").unwrap().id, "1");
    assert_eq!(pick(all(), "Snow").unwrap().id, "Snow", "an id goes first");
    let error = |w: &str| pick(all(), w).err().unwrap().to_string();
    assert!(error("snow").contains("2, 3"), "{}", error("snow"));
    assert!(error("../x").contains("no wallpaper"));
}

#[test]
fn what_is_shown_is_recognised() {
    let l = Listed { folder: PathBuf::from("/home/a/Lib/Orbit"), id: "Orbit".into(), title: "Orbit".into() };
    assert!(l.is_shown_by("/home/a/Lib/Orbit"));
    assert!(l.is_shown_by("file:///home/a/Lib/Orbit/video.mp4\n"));
    assert!(l.is_shown_by(r"C:\Users\A\AppData\Roaming\wallkiln\web\orbit\index.html"));
    assert!(l.is_shown_by("/home/a/.local/share/wallkiln/web/Orbit~2/index.html"));
    assert!(!l.is_shown_by("/home/a/Lib/Orbit 2/index.html"));
    assert!(!l.is_shown_by("/home/a/.local/share/wallkiln/web/Orbit 2/index.html"));
    assert!(!l.is_shown_by("/home/a/.local/share/wallkiln/web/Orbital/index.html"));
}

#[test]
fn base64_is_right() {
    for (from, to) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
        assert_eq!(base64(from.as_bytes()), to);
    }
    assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
}

#[test]
fn a_wallpaper_is_designed() {
    let tmp = temp("design");
    let (mut s, allowed) = (server(&tmp), yes(&[tmp.join("in")]));
    std::fs::write(tmp.join("in/photo.png"), b"x").unwrap();
    std::fs::write(tmp.join("in/clip.mp4"), b"x").unwrap();
    let mut ask = |name: &str, args: Value| ask(&mut s, &allowed, name, args);

    let all = ask("layer_reference", json!({})).unwrap();
    assert!(all["samples"].as_array().unwrap().contains(&json!("Snowy night")));
    assert_eq!(all["types"]["particles"]["kind"]["one_of"][0], "snow");
    let text = ask("layer_reference", json!({"type": "text"})).unwrap();
    assert_eq!(text["fields"]["opacity"]["range"], json!([0, 100]));

    let made = ask("start_design", json!({"width": 2560, "height": 1440, "background": "#000010", "title": "Test"})).unwrap();
    assert_eq!((&made["design"], &made["width"]), (&json!("d1"), &json!(2560)));
    let added = ask("add_layer", json!({"design": "d1", "type": "text", "fields": {"text": "Hi", "expose": true}})).unwrap();
    assert_eq!((&added["layer"]["x"], &added["layer"]["size"]), (&json!(1280), &json!(90)), "with the editor's own defaults");
    ask("add_layer", json!({"design": "d1", "type": "shape", "fields": {"warp": "water"}, "position": 0})).unwrap();

    // What is wrong is said, and changes nothing.
    let before = ask("get_design", json!({"design": "d1"})).unwrap();
    assert_eq!(before["design"]["format"], 3, "as the editor would save it");
    assert_eq!(before["design"]["layers"][0]["id"], "l2");
    for (name, args, why) in [
        ("add_layer", json!({"design": "d1", "type": "script"}), "no layer type"),
        ("add_layer", json!({"design": "d1", "type": "image"}), "needs \"asset\""),
        ("add_layer", json!({"design": "d1", "type": "music"}), "needs \"files\""),
        ("add_layer", json!({"design": "d1", "type": "music", "fields": {"files": ["none.ogg"]}}), "no file"),
        ("add_layer", json!({"design": "d1", "type": "music", "fields": {"files": ["a.ogg"], "blur": 5}}), "no field \"blur\""),
        ("add_layer", json!({"design": "d1", "type": "image", "fields": {"asset": "other.png"}}), "no file"),
        ("add_layer", json!({"design": "d1", "type": "image", "fields": {"asset": "../../x.png"}}), "no file"),
        ("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"opacity": 200}}), "0 to 100"),
        ("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"opacity": "50"}}), "0 to 100"),
        ("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"color": "red"}}), "#ff8800"),
        ("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"id": "x"}}), "no field \"id\""),
        ("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"__proto__x": 1}}), "no field"),
        ("change_layer", json!({"design": "d1", "layer": "l9", "fields": {}}), "no layer \"l9\""),
        ("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"blend": "burn"}}), "one of"),
        ("set_keyframes", json!({"design": "d1", "layer": "l1", "track": "place", "keys": [{"t": 99}]}), "0 to 10"),
        ("get_design", json!({"design": "d7"}), "no design"),
    ] {
        let said = ask(name, args.clone()).unwrap_err();
        assert!(said.contains(why), "{args}: {said}");
    }
    assert_eq!(ask("get_design", json!({"design": "d1"})).unwrap(), before);

    ask("add_file", json!({"design": "d1", "path": tmp.join("in/photo.png").to_string_lossy()})).unwrap();
    ask("add_file", json!({"design": "d1", "path": tmp.join("in/clip.mp4").to_string_lossy()})).unwrap();
    assert!(ask("add_layer", json!({"design": "d1", "type": "video", "fields": {"asset": "photo.png"}})).is_err());
    ask("add_layer", json!({"design": "d1", "type": "image", "fields": {"asset": "photo.png"}})).unwrap();
    let keys = json!([{"t": 5, "x": 900}, {"t": 0, "x": 100, "y": 200, "ease": "in-out"}]);
    let keyed = ask("set_keyframes", json!({"design": "d1", "layer": "l1", "track": "place", "keys": keys})).unwrap();
    let place = &keyed["layer"]["keys"]["place"];
    assert_eq!((&place[0]["t"], &place[0]["e"], &place[1]["y"]), (&json!(0), &json!("in-out"), &json!(720)));
    assert!(ask("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"x": 5}})).unwrap_err().contains("set_keyframes"));
    ask("set_keyframes", json!({"design": "d1", "layer": "l1", "track": "place", "keys": []})).unwrap();
    ask("remove_layer", json!({"design": "d1", "layer": "l2"})).unwrap();
    ask("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"code": "function update() { thisLayer.rot += 1; }"}})).unwrap();
    assert_eq!(ask("get_design", json!({"design": "d1"})).unwrap()["design"]["format"], 5);
    assert!(ask("change_design", json!({"design": "d1", "code": "x".repeat(20001)})).unwrap_err().contains("20000"));
    let without = ask("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"code": ""}})).unwrap();
    assert!(without["layer"].get("code").is_none());

    let d = ask("get_design", json!({"design": "d1"})).unwrap();
    assert_eq!((&d["design"]["format"], d["design"]["layers"].as_array().unwrap().len()), (&json!(1), 2));
    assert!(d["design"]["layers"][0].get("keys").is_none());
    let settings = design::ask("settings", &d["design"], &json!({})).unwrap();
    assert_eq!((&settings["l1_text"]["value"], &settings["l1_color"]["value"]), (&json!("Hi"), &json!("1 1 1")));
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn an_assistant_makes_pixel_art_of_a_sheet_of_frames() {
    let tmp = temp("sheet");
    let (mut s, allowed) = (server(&tmp), yes(&[tmp.join("in")]));
    std::fs::write(tmp.join("in/sheep.png"), b"x").unwrap();
    let mut ask = |name: &str, args: Value| ask(&mut s, &allowed, name, args);

    let image = ask("layer_reference", json!({"type": "image"})).unwrap();
    assert_eq!(image["fields"]["cols"]["range"], json!([1, 64]));
    assert!(image["fields"]["pixel"]["about"].as_str().unwrap().contains("pixel art"));
    let all = ask("layer_reference", json!({})).unwrap();
    assert!(all["every_layer"].get("sortY").is_some(), "every layer can be ordered by height");

    ask("start_design", json!({"width": 640, "height": 360})).unwrap();
    ask("add_file", json!({"design": "d1", "path": tmp.join("in/sheep.png").to_string_lossy()})).unwrap();
    let sheet = json!({"asset": "sheep.png", "w": 48, "h": 40, "pixel": true, "flip": true, "cols": 6, "rows": 8, "row": 1, "fps": 9, "sortY": true});
    let added = ask("add_layer", json!({"design": "d1", "type": "image", "fields": sheet})).unwrap();
    assert_eq!((&added["layer"]["cols"], &added["layer"]["flip"]), (&json!(6), &json!(true)));
    ask("add_layer", json!({"design": "d1", "type": "text", "fields": {"text": "Baa", "sortY": true}})).unwrap();
    for (fields, why) in [(json!({"cols": 0}), "1 to 64"), (json!({"fps": 99}), "0 to 60"), (json!({"flip": "yes"}), "true or false")] {
        let said = ask("change_layer", json!({"design": "d1", "layer": "l1", "fields": fields})).unwrap_err();
        assert!(said.contains(why), "{fields}: {said}");
    }
    assert_eq!(ask("get_design", json!({"design": "d1"})).unwrap()["design"]["format"], 6, "as the editor would save it");
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn an_assistant_adds_a_model_and_turns_it_in_depth() {
    let tmp = temp("model");
    let (mut s, allowed) = (server(&tmp), yes(&[tmp.join("in")]));
    std::fs::write(tmp.join("in/chair.glb"), b"x").unwrap();
    std::fs::write(tmp.join("in/photo.png"), b"x").unwrap();
    let mut ask = |name: &str, args: Value| ask(&mut s, &allowed, name, args);

    let model = ask("layer_reference", json!({"type": "model"})).unwrap();
    assert_eq!(model["fields"]["form"]["one_of"], json!(["knot", "ring", "ball", "cube"]));
    assert_eq!(model["keyframe_tracks"]["tilt"], json!(["rotX", "rotY"]));
    ask("start_design", json!({})).unwrap();
    for file in ["chair.glb", "photo.png"] {
        ask("add_file", json!({"design": "d1", "path": tmp.join("in").join(file).to_string_lossy()})).unwrap();
    }
    ask("add_layer", json!({"design": "d1", "type": "model", "fields": {"form": "ball", "metal": 90}})).unwrap();
    let file = json!({"asset": "chair.glb", "material": "file", "color": "#ffffff", "z": -300});
    ask("add_layer", json!({"design": "d1", "type": "model", "fields": file})).unwrap();
    for (fields, why) in
        [(json!({"asset": "photo.png"}), "model/"), (json!({"form": "teapot"}), "form is one of"), (json!({"lens": 170}), "5 to 60")]
    {
        let said = ask("change_layer", json!({"design": "d1", "layer": "l2", "fields": fields})).unwrap_err();
        assert!(said.contains(why), "{fields}: {said}");
    }
    let keys = json!([{"t": 0, "rotX": 0, "rotY": 0}, {"t": 5, "rotY": 180}]);
    ask("set_keyframes", json!({"design": "d1", "layer": "l2", "track": "tilt", "keys": keys})).unwrap();
    ask("set_keyframes", json!({"design": "d1", "layer": "l2", "track": "depth", "keys": [{"t": 0, "z": 10}]})).unwrap();
    assert!(ask("set_keyframes", json!({"design": "d1", "layer": "l1", "track": "depth", "keys": [{"t": 0, "x": 1}]})).is_err());
    assert_eq!(ask("get_design", json!({"design": "d1"})).unwrap()["design"]["format"], 7);
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn an_assistant_gives_a_wallpaper_sounds_for_its_code() {
    let tmp = temp("sounds");
    let (mut s, allowed) = (server(&tmp), yes(&[tmp.join("in")]));
    std::fs::write(tmp.join("in/bleat.ogg"), b"x").unwrap();
    std::fs::write(tmp.join("in/photo.png"), b"x").unwrap();
    let mut ask = |name: &str, args: Value| ask(&mut s, &allowed, name, args);

    ask("start_design", json!({})).unwrap();
    for file in ["bleat.ogg", "photo.png"] {
        ask("add_file", json!({"design": "d1", "path": tmp.join("in").join(file).to_string_lossy()})).unwrap();
    }
    for (sounds, why) in [(json!(["moo.ogg"]), "no file"), (json!(["photo.png"]), "OGG, MP3 or WAV"), (json!("bleat.ogg"), "array")] {
        let said = ask("change_design", json!({"design": "d1", "sounds": sounds})).unwrap_err();
        assert!(said.contains(why), "{sounds}: {said}");
    }
    ask(
        "change_design",
        json!({"design": "d1", "sounds": ["bleat.ogg"], "code": "function cursorDown() { engine.playSound('bleat.ogg'); }"}),
    )
    .unwrap();
    let d = ask("get_design", json!({"design": "d1"})).unwrap();
    assert_eq!((&d["design"]["sounds"], &d["design"]["format"]), (&json!(["bleat.ogg"]), &json!(6)));
    let help = ask("layer_reference", json!({"type": "shape"})).unwrap();
    let about = help["fields"]["code"]["about"].as_str().unwrap();
    assert!(about.contains("cursorDown") && about.contains("engine.playSound"), "{about}");
    ask("change_design", json!({"design": "d1", "sounds": []})).unwrap();
    assert!(ask("get_design", json!({"design": "d1"})).unwrap()["design"].get("sounds").is_none());
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn every_sample_can_be_begun_and_old_designs_go() {
    let tmp = temp("samples");
    let (mut s, allowed) = (server(&tmp), yes(&[]));
    let samples = ask(&mut s, &allowed, "layer_reference", json!({})).unwrap()["samples"].take();
    for name in samples.as_array().unwrap() {
        let made = ask(&mut s, &allowed, "start_design", json!({ "sample": name }));
        assert!(made.is_ok(), "{name}: {made:?}");
    }
    assert!(ask(&mut s, &allowed, "start_design", json!({"sample": "Nothing"})).unwrap_err().contains("Snowy night"));
    for _ in 0..9 {
        ask(&mut s, &allowed, "start_design", json!({})).unwrap();
    }
    assert!(ask(&mut s, &allowed, "get_design", json!({"design": "d1"})).is_err());
    assert_eq!(std::fs::read_dir(tmp.join("work")).unwrap().count(), 8, "their files go too");
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn an_assistant_gives_a_wallpaper_settings() {
    let tmp = temp("settings");
    let (mut s, allowed) = (server(&tmp), yes(&[]));
    let mut ask = |name: &str, args: Value| ask(&mut s, &allowed, name, args);
    ask("start_design", json!({})).unwrap();
    ask("add_layer", json!({"design": "d1", "type": "shape"})).unwrap();
    let bind = |fields: Value| json!({"design": "d1", "layer": "l1", "fields": fields});
    assert!(ask("change_layer", bind(json!({"bind": {"opacity": "s1"}}))).unwrap_err().contains("no setting"));
    let settings = json!([{"id": "s1", "kind": "slider", "label": "How bright", "min": 0, "max": 100, "value": 60},
        {"id": "s2", "kind": "choice", "label": "Scene", "options": [{"label": "Day", "value": "day"}, {"label": "Night", "value": "night"}]}]);
    ask("change_design", json!({"design": "d1", "settings": settings})).unwrap();
    ask("change_layer", bind(json!({"bind": {"opacity": "s1"}, "showWhen": {"setting": "s2", "is": "night"}}))).unwrap();
    for (fields, why) in [
        (json!({"bind": {"color": "s1"}}), "cannot give color"),
        (json!({"bind": {"id": "s1"}}), "cannot be bound"),
        (json!({"showWhen": {"setting": "s2", "is": "dusk"}}), "one of its values"),
    ] {
        let said = ask("change_layer", bind(fields)).unwrap_err();
        assert!(said.contains(why), "{said}");
    }
    let d = ask("get_design", json!({"design": "d1"})).unwrap()["design"].clone();
    assert_eq!((&d["format"], &d["settings"][1]["value"]), (&json!(8), &json!("day")));
    ask("change_design", json!({"design": "d1", "settings": []})).unwrap();
    let d = ask("get_design", json!({"design": "d1"})).unwrap()["design"].clone();
    assert!(d["format"] == 1 && d["layers"][0].get("bind").is_none() && d["layers"][0].get("showWhen").is_none(), "{d}");
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn an_assistant_gives_a_layer_effects() {
    let tmp = temp("effects");
    let (mut server, allowed) = (server(&tmp), yes(&[]));
    let mut ask = |name: &str, args: Value| ask(&mut server, &allowed, name, args);
    ask("start_design", json!({})).unwrap();
    ask("add_layer", json!({"design": "d1", "type": "shape", "fields": {"effects": [{"kind": "ripple", "amount": 8}, {"kind": "tint", "color": "#112233"}]}})).unwrap();
    let d = ask("get_design", json!({"design": "d1"})).unwrap()["design"].clone();
    let fx = &d["layers"][0]["effects"];
    assert_eq!(
        (&d["format"], &fx[0]["id"], &fx[0]["amount"], &fx[0]["speed"], &fx[1]["color"]),
        (&json!(9), &json!("e1"), &json!(8), &json!(50), &json!("#112233"))
    );
    for (wrong, says) in [
        (json!([{"kind": "sparkle"}]), "ripple"),
        (json!([{"kind": "ripple", "amount": 9999}]), "120"),
        (json!([{"kind": "ripple", "colour": 1}]), "amount"),
    ] {
        let e = ask("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"effects": wrong}})).unwrap_err();
        assert!(e.contains(says), "{e}");
    }
    let e = ask("change_layer", json!({"design": "d1", "layer": "l1", "fields": {"effects": [{"kind": "blend", "asset": "none.png"}]}}))
        .unwrap_err();
    assert!(e.contains("none.png"), "{e}");
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn an_assistant_draws_a_path_and_sends_layers_along_it() {
    let tmp = temp("paths");
    let (mut server, allowed) = (server(&tmp), yes(&[]));
    let mut ask = |name: &str, args: Value| ask(&mut server, &allowed, name, args);
    ask("start_design", json!({})).unwrap();
    ask("add_layer", json!({"design": "d1", "type": "path", "fields": {"points": [{"x": -0.5, "y": 0}, {"x": 0.5, "y": 0, "ix": -0.1}], "closed": false}})).unwrap();
    ask("add_layer", json!({"design": "d1", "type": "shape", "fields": {"way": "l1", "waySpeed": 90}})).unwrap();
    ask("add_layer", json!({"design": "d1", "type": "text", "fields": {"curve": "l1"}})).unwrap();
    ask("add_layer", json!({"design": "d1", "type": "particles", "fields": {"kind": "own", "from": "path", "fromPath": "l1", "tints": 2, "burst": true}})).unwrap();
    ask("set_keyframes", json!({"design": "d1", "layer": "l2", "track": "way", "keys": [{"t": 0, "wayAt": 0}, {"t": 5, "wayAt": 100}]}))
        .unwrap();
    for (layer, fields, why) in [
        ("l2", json!({"way": "l3"}), "path"),
        ("l4", json!({"onDeath": "l2"}), "own"),
        ("l1", json!({"points": [{"x": 0, "y": 0}]}), "points"),
        ("l4", json!({"floor": "sticky"}), "bounce"),
    ] {
        let said = ask("change_layer", json!({"design": "d1", "layer": layer, "fields": fields})).unwrap_err();
        assert!(said.contains(why), "{said}");
    }
    let d = ask("get_design", json!({"design": "d1"})).unwrap()["design"].clone();
    assert_eq!((&d["format"], &d["layers"][1]["wayTurn"], &d["layers"][0]["points"][1]["ix"]), (&json!(10), &json!(true), &json!(-0.1)));
    ask("remove_layer", json!({"design": "d1", "layer": "l1"})).unwrap();
    let d = ask("get_design", json!({"design": "d1"})).unwrap()["design"].clone();
    assert!(d["layers"][0].get("way").is_none() && d["layers"][0].get("keys").is_none() && d["layers"][1].get("curve").is_none(), "{d}");
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn only_a_key_that_was_not_revoked_opens() {
    let tmp = temp("keys");
    let mut s = server(&tmp);
    let mut allowed = yes(&[]);
    assert!(ask(&mut s, &allowed, "layer_reference", json!({})).is_ok());
    allowed.keys = vec![guests::Key::of("Other", "another")];
    assert!(ask(&mut s, &allowed, "layer_reference", json!({})).unwrap_err().contains("revoked"));
    allowed.keys.clear();
    assert!(ask(&mut s, &allowed, "layer_reference", json!({})).is_err());
    // No key at all is none of them, also when a broken entry has no hash.
    s.key = guests::hash("");
    allowed.keys = vec![guests::Key::of("Empty", ""), guests::Key { name: "Broken".into(), ..Default::default() }];
    assert!(ask(&mut s, &allowed, "layer_reference", json!({})).is_err());
    std::fs::remove_dir_all(&tmp).unwrap();
}
